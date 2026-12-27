# Roadmap log

History for [`ROADMAP.md`](../ROADMAP.md): the full text of each closed step and the measurement
detail that used to sit inside the roadmap items. `ROADMAP.md` keeps the open work (since
2026-10-26 without a one-line log); the detail is here, newest first.

## Progress log

### HLG trials

Steering 2026-12-19. Test specifications for open WS4 steps. Device verdict so far: WS4.11 (2026-12-21).
Background, shot counts and the acceptance checklist: [`HLG_LOOK_PLAN.md`](HLG_LOOK_PLAN.md).

hdr-analyze owns grading and calibration. The subtitle add-on owns worker compatibility and
rollout under H1.34–H1.37. Production HLG stays measured until the add-on's H1.37
pre-production device test passes and the owner approves rollout. Stage Sweetpea S02E02
and a brighter HLG title in the development corpus for WS4.13.

- **WS4.11** Cut to one short viewing (owner, 2026-12-19). 8.4 playback and the composer are already
  confirmed on the C9 (P8, WS6.6). Open is whether the C9 applies L3 and L8 in an 8.4 RPU: the pulse
  rounds that showed it used 8.1 files. One file on the Shield TV Pro into the LG OLED C9 in Dolby Vision
  Cinema, played through Jellyfin (owner, 2026-12-21), where those rounds used Plex. The L1 section
  is the positive control inside the file. Dropped: the 8.1 control. Those rounds cover L1, the L3
  average and L8 saturation. They pulsed L8 slope, not power, so if only the power section is steady,
  pulse power in an 8.1 file before ruling it out. Deferred until a control responds: the 100 and
  600-nit split, Nuvio manifest playback and seeking. Gate: the owner reports pulse or steady per
  section. Advance only responsive controls; if only L8 responds, replan the steps that need L3. If
  neither L3 nor L8 responds, the HLG grading steps (WS4.12 onward) stop and HLG conversions stay
  measured. If the L1 section is steady too, the test says nothing about L3 and L8: check the chain.
  Built 2026-12-19 at 274204d: a 130 s lossless 4K HLG file (12 greys from 0.05 to
  1000 nits, 12 colours) with the `bt2100` composer and CM v4.0. Five 24 s sections in a shuffled
  order switch one field every 2 s: L1 average 1500 ↔ 2400 codes, L3 average offset 0 ↔ +900, L8
  power 1024 ↔ 3072, L8 saturation gain 1024 ↔ 3072 (L8 on the 100, 600 and 1000-nit targets
  together), and none (control). Scene refresh falls on the same cadence in every section. Checked on
  the finished MKV: Profile 8.4 record (compatibility ID 4), the extracted RPUs equal the written ones
  byte for byte, each section changes only its own field, and all 3250 decoded frames equal the
  pattern. Rebuilt 2026-12-21 at HEVC level 5.1 (x265 had written 8.5), same plan and RPUs. Handed
  off as the Jellyfin collection "WS4.11 HLG Dolby Vision pulse". Files and key:
  `~/mkvdovi-work/ws4-11-pulse84-2026-12-19/` on the Oracle host. Viewed 2026-12-21 (owner, Dolby
  Vision badge shown), every section as the key predicts: 1, L8 saturation, pulsed the colours with
  the greys steady; 2, L8 power, 4, L1 average, and 5, L3 average, pulsed the whole picture's
  brightness; 3, the control, stayed steady. So both L3 and L8 respond in 8.4.
- **WS4.12** Record active-area mean linear BT.2020 luminance for HLG in the sidecar using
  the selected 8.4 reconstruction. Invalidate stale measurements by mapping, reference peak,
  crop and sampling. Gate: CPU reference and CUDA agree for both composers on ramps, bars,
  chroma patches and range boundaries. PQ results and measured HLG L1 stay unchanged.
  Run `scripts/cuda-parity.sh`.
- **WS4.20** Support opt-in `l3` on generated 8.4 CM v4.0 conversions and playback manifests.
  Restore measured minus written L1 within signed limits. Preserve L1 policy (P10.3, P10.5).
  Check effective min ≤ average ≤ max after quantization. Fall back to measured correction then
  neutral with a reason when a creative fit fails. Test Sweetpea S02E02 starts 248, 6359 and
  66158 (average/max codes 62/62, 131/406, 62/62), true black and fades. Gate: black stays
  black, off stays byte-identical and `--verify` agrees with manifest-built RPUs frame by frame,
  including leading pictures and variable timestamps.
- **WS4.13** Add opt-in 8.4 `auto` with bounded per-target L8 power and saturation.
  Use WS4.12 luminance for dark weighting. Compare neutral and half the PQ strengths before
  trying full strength. Protect fades, faces and saturated highlights. Gate: decoded target and
  fallback tests plus the owner's blinded C9 comparison of off, L3 and auto on Sweetpea and a
  brighter HLG title. Keep native HLG as a separate reference. Keep off as default pending an
  explicit decision.
- **WS4.21** Extend the existing #198/#199 blind viewer in `tools/display_sim/src/preview/`
  to composer-matched 8.4. Compare open curve and proxy, label simulated output, reject mismatched
  identity, timing, composer or unsupported controls. Gate: reference patches match WS4.12,
  blind keys stay hidden and `tool:display_sim` passes with PQ regression tests.
- **WS4.14** Enable `scripts/look-advisor` on verified HLG sidecars. Use matching contact
  sheets covering shadows, extremes and transitions. Supply measured and written statistics,
  auto baseline and HLG limits. Claude proposes parameters and Rust validates and writes them.
  Gate: tests fail on the parent and pass for matching inputs, stale proposals, wrong mapping,
  out-of-range parameters and reproducible RPUs from a saved look. Preserve PQ.
- **WS4.22** Compare advised and deterministic HLG grades on both WS4.13 titles.
  Report duration-weighted changes and percentiles for effective L1, target power and saturation,
  neutral and fallback shares. Separate proxy luminance and clipping from observations on the C9.
  Gate: repeat randomized comparisons with fixed TV settings and record owner verdicts on shadow
  detail, faces, highlights and pumping. Prefer the simpler grade on ties or regressions.
  No default change or paid reruns without approval.
- **WS4.23** Audit decoded 8.4 metadata against `docs/RPU_BUILDER.md`. Check L5 against
  changing bars, trace L6 assumptions and compare MaxFALL with frame averages, verify L9 primaries,
  L11 content and L254 signaling. Document L2 saturation-only compatibility limits. Gate: fixtures
  decode expected blocks and distinguish assumed values from measured ones.
- Defer L10, extended L8 mid-contrast, clipping and six-vector colour until device evidence
  justifies builder, manifest, player and preview changes. No HDR10-trained residual model
  without held-out HLG references. Keep P14 reshaping and P16.6 separate.

### 2026-12-27: WS4.30 The look advisor sees the studio's trims and the measured light (PR #240)

- [WS4.30][desk] The advisor sees the measured minimum, average and peak and, for a graded film, the studio's L2
  trims: of each shot on the sheets, and as a summary over all shots (owner, 2026-12-27). Gate: tests red on the parent with hand-worked trims on a B-frame clip;
  unreadable trims still give a look, and stderr, the prompt and the note say so; the look file is unchanged.
- **Why:** the player drops the studio's lift, gain and gamma when it adds CM v4.0 to a CM v2.9 film, and Claude
  was not told what they were. It judged every title from contact sheets and one light level a shot.
- **Result:** the prompt lists each shown shot's minimum, average and peak in nits and, for a graded film, the
  studio's five trims at 100 and 600 nits, with a summary over all shots. `sheets.tsv` has the same values. The
  note's `studio_trims` says whether they were shown. The look file and the command line did not change.
- **Evidence:** `mkvdovi/tests/look_advisor_numbers.rs`. Its trims are worked out by hand on a clip with B-frames,
  where decode order and presentation order differ; its first seven tests failed on the parent. The gate passed on
  the Oracle host with `dovi_tool` 2.3.5.
- **Not measured:** a real graded film, whether Claude's choices change, and the time to read a whole film's RPUs.

### 2026-12-23: WS4.27 The manifest of a graded film without a GPU (PR #236)

- [WS4.27][desk] `mkvdovi manifest` asks for the light measurement and reads sidecar v10. Gate: a light sidecar never
  passes as a full one, nor the reverse; HDR10 and HLG manifests byte-identical.
- **Result:** `mkvdovi manifest --light` runs the analyzer's light measurement and writes the manifest and the look. The
  sidecar is version 10 with `analysis.sampling`; mkvdovi reads it only in such a run, under the names
  `<stem>_light.bin.*`, and any other run refuses it. The look advisor reads it too.
- **Evidence:** `mkvdovi/tests/manifest_light.rs` puts each kind of measurement under the other's name: both are
  measured again. Seven manifests of HDR10, HLG and Dolby Vision clips (looks `auto`, `l3` and off, CM v2.9, two
  analysis qualities) have the same bytes, side files and messages as with `main`. One real Profile 7 cut of a minute
  took 53 s on the loaded Oracle host and has the averages of WS4.26's acceptance run.

### 2026-12-23: E1.5 A stack overflow in the frame analysis (PR #235)

- [E1.5][gpu] `every_chroma_pair_gets_the_same_hue_bin_on_the_gpu_and_the_cpu` once ended in a stack overflow on
  Modal (L4, 2026-12-22); the same commit passed when repeated. Find the cause before E1.4 blocks on it. Gate: the
  cause named, or 20 runs of that test without a crash.
- **Cause:** `FrameAccumulator::new` built its histograms (32 KiB, 4 KiB and 2 KiB) on the stack before boxing them, and
  rayon nests the parts of a frame on one worker, whose stack is 2 MiB. How deep it nests is chance. The crash came
  twice on Modal, on an L4 and on a T4, and has nothing to do with the GPU.
- **Evidence:** on the Oracle host the CPU half of that test crashed in every run with up to 1 MiB of worker stack in a
  debug build, and the optimized analyzer with up to 256 KiB. With the histograms created on the heap, both run with
  64 KiB. `a_frame_is_measured_on_a_small_stack` (256 KiB) crashes without the change. `cuda-parity` passes, so no
  measured value moved.

### 2026-12-23: P15.8 mkvdovi writes the manifest while the film arrives (PR #234)

- [P15.8][desk] `mkvdovi manifest --read-url --live-dir` writes the header and chunks. Gate: joined chunks equal the
  finished manifest for HLG, and for HDR10 with and without stated MaxCLL; no flag, no change. Needs: P15.6, P15.7.

Evidence:

- `mkvdovi/tests/live_manifest.rs`: the joined parts equal the finished manifest for HLG, for HDR10 with stated light
  levels and without them, with the looks `auto`, `l3`, a look file and `off`. Through the address each manifest has the
  bytes of a run with neither flag.
- `mkvdovi/tests/manifest_address.rs`: every request of a run fails once, as a dropped connection and as a 503, on an
  HDR10 film and on a CM v4.0 film. None gives a manifest or the final status 65.
- Without the flags, eight sample films gave the tool calls, exit status and manifest bytes of the build before.
- Workspace gate, `clippy-cuda`, `l1-regression` and `scripts/gpu-parity.sh` pass. A real 4K film on a GPU is the add-on's
  H1.42.
- Self-check: the pre-PR panel confirmed six findings. Five are fixed; the contract lists of `CLAUDE.md` and
  `AGENTS.md` still lack the live log.

Resolution: `--read-url` and `--live-dir` also work alone. MediaInfo is asked in its fast mode once and in full at the
end, and both answers must agree. The film's last shot never closes a chunk, so the last chunk always has a shot.

### 2026-12-22: WS4.26 Measure a graded film from its keyframes (PR #233)

- [WS4.26][gpu] `hdr_analyzer_mvp --light`: the studio's shot list, every keyframe, and a full decode only of shots
  whose lift is uncertain. Gate: on 12 development cuts no lift, L8 or L2 code more than 20 off; equal files
  for every thread count; ordinary runs byte-identical.
- **Result:** `--light` reads the shots (`scene_refresh_flag`) and L4 of a CM v2.9 film, decodes every keyframe, and
  decodes a shot in full when its keyframes do not settle its lift. It writes sidecar version 10
  (`analysis.sampling`) and the AU table, no `.bin`. No reader accepts version 10 before WS4.27.
- **Evidence:** the yardstick is a full decode on the studio's own shot list. On 12 cuts of a minute (224 shots) the
  worst lift is 9 codes off and the worst L8 or L2 code 3, with equal files for 1 and 3 threads. Ordinary runs
  write the same bytes as `main` on four clips (two graded films, PQ, HLG) with four option sets. Workspace tests,
  both clippy runs, the L1 gate and `cuda-parity` on Modal pass.
- **Found in review:** each cut starts in the warm-up, which hid a weak spot. Behind a still opening of 20
  keyframes, a shot of 14 pictures whose L4 rises far above that of its two keyframes came out 98 codes off. A
  shot is now decoded in full when L4 moves its mean by more than 40 codes or one picture by more than 150, and
  the scatter between keyframes is never taken below 25 codes. In simulations on the same measurements (still
  openings, the cuts joined in 12 random orders) the worst lift is 18, for at most 2% more pictures.
- **Not settled:** those limits were chosen on all 12 cuts, so no unseen cut is left. WS4.28 checks a whole film.
- **Damaged films:** FFmpeg 8 drops a picture whose reference is missing, and the film is refused. FFmpeg 7.1 and
  older fill the gap with grey and do not say so; `--light` then measures what a full run measures.
- **Speed:** on three cores of the Oracle host, with its services running, 0.8 and 0.5 times playback speed on two
  dark cuts, before the review fixes. Decoding takes nearly all of it, about 0.2 s of CPU per 4K picture.

### 2026-12-22: P15.7 Final shots while the analysis runs (PR #232)

- [P15.7][desk] The analyzer reads a loopback URL (`--read-url`) and logs each shot once it is final. Gate: live
  shots equal the offline ones, also with `--min-scene-length 24`; other outputs byte-identical; a stream cut
  short fails the run; `scripts/gpu-parity.sh` passes.

Evidence:

- `hdr_analyzer_mvp/tests/live_run.rs`: the log's shots and rows are the sidecar's scenes and the AU table, a run
  through a loopback address gives the same files as one from disk, and shots of a file come out while its last fifth
  has not arrived.
- `scripts/gpu-parity.sh` on Modal: the live shots are the final ones on the CPU and on CUDA.
- Workspace gate, `clippy-cuda` and `l1-regression` pass.
- Review: Codex and CodeRabbit found a log path that could damage the finished files, an error text that could repeat
  the address, a log check that counted rows and two test defects. All are fixed. Gemini 4 Neon found nothing.

Resolution: `--live-log PATH` writes JSON lines (`docs/FORMAT_COMPATIBILITY.md`). `--read-url` takes a loopback
address, opens only Matroska files and reads through its own range reader, so nothing in a file can open another address.

### 2026-12-22: P15.6 The live manifest format and its matcher (PR #231)

- [P15.6][desk] The live format (header, numbered chunks of final shots) and an `AuMatcher` that answers "not
  there yet" in `dovi_rpu_builder`. Gate: version 1 tests unchanged; a B-frame fixture split at every valid
  border gives version 1's verdicts; a gap, a repeat or another file's chunk is refused.

Evidence:

- `dovi_rpu_builder/src/manifest/live/tests/`: `every_split_gives_the_verdicts_of_the_finished_manifest` cuts
  B-frame fixtures at every valid border, with and without a look, and feeds every AU. Repeats, gaps, chunks of
  another file and chunks that break the chunk rule are refused and change nothing. The version 1 tests are unchanged.
- The 21 manifests stored on the owner's host, replayed in chunks of about 240 pictures, gave version 1's verdicts.
- Workspace gate, `rpu_builder_check` and `display_sim` pass.
- Review: Codex found two defects in the matcher and CodeRabbit one in `cut_chunk` and one in the docs, all fixed with
  a test that failed before. Gemini 4 Neon found nothing.

Resolution: the format is in `docs/LIVE_MANIFEST.md`. The last chunk carries `last`, so there is no separate end
message. `cut_chunk` gives a chunk the shortest run of AU rows, so a rerun on another GPU gives the same chunks.

### 2026-12-22: WS4.25 The advisor's prompt names a studio's grade (PR #229)

- [WS4.25][desk] Tell the look advisor when a title carries a studio's Dolby Vision grade (owner,
  2026-12-22): the player adds the look to that grade's trims, which the sheets do not show. Gate: a
  parent-red test on a CM v2.9 clip's prompt and note; the HDR10 prompt stays byte-identical.

- **Why:** the subtitles add-on asks the advisor for CM v2.9 Dolby Vision titles too, and the NuvioTV
  player adds that look to the studio's 100-nit trims. The prompt called each of them an ungraded
  HDR10 title, and the contact sheets cannot show the trims.
- **Evidence:** `a_dolby_vision_title_s_prompt_says_the_studio_s_grade_stays` runs the advisor on a
  CM v2.9 clip and reads the prompt and the note's `studio_grade`; the parent has neither. The HDR10
  prompt equals main's, compared through both versions' `build_prompt`. The contract gate is green.
- **Not measured:** whether the new prompt changes Claude's choices. No paid call ran.

Resolution: the prompt has a second opening, chosen by ffprobe's Dolby Vision configuration record.
The look file, the bounds and the retries are unchanged.

### 2026-12-22: E13.18 Split the chroma-siting module of the HLG fitting tool (PR #228)

Step text:

- [E13.18][desk][batch] Split `tools/fit_hlg_composer/src/siting.rs` (803 lines, limit 800) as a
  pure move. Gate: `tool:fit_hlg_composer`, and a diff that shows only moved blocks.

- **Evidence (PR #228):** `src/siting.rs` is now `src/siting/mod.rs` (586 lines), `spec.rs` (162),
  `resample.rs` (76) and `tests.rs` (193). A line-exact comparison with the old file found every
  line in its old order. Only `mod` and `use` lines, module docs and 9 visibility prefixes are
  new, and the tests lost one indentation level. The same 14 tests before and after.
  `tool:fit_hlg_composer` and the workspace gate pass.
- **Resolution:** a pure move; `siting::<item>` paths stay valid.

### 2026-12-22: E13.19 Split the L1 scoring tool (PR #227)

Step text:

- [E13.19][desk][batch] Split `tools/l1_diff/src/main.rs` (948 lines, limit 800) as a pure move with the
  CLI unchanged. Gate: `tool:l1_diff` and the L1
  regression gate without `--update`, and a diff that shows only moved blocks.

- **Evidence (PR #227):** `src/main.rs` went from 1293 lines (964 of them code) to 585, with
  `alignment.rs` (175), `scoring.rs` (236) and `tests.rs` (330) beside it. A line-exact comparison
  found every line in its old order. New are `mod` and `use` lines, module docs, 25 visibility
  prefixes and three signatures that rustfmt wrapped. `--help` and the test list are
  byte-identical. `tool:l1_diff`, the L1 regression gate without `--update`, the CUDA clippy and
  the workspace gate pass.
- **Resolution:** a pure move with the CLI unchanged. `L1Sidecar` stays in `main.rs`. E13.20 can start.

### 2026-12-22: E1.3 CI proves that a broken kernel fails its check (PR #226)

Step text:

- [E1.3][desk][batch] Prove that CI's NVRTC check of `kernels.cu` goes red on a broken kernel: a new
  test script under `scripts/ci/tests/`, run by the lint job of `.github/workflows/ci.yml`, gives
  `scripts/gen-kernels-ptx.sh --check` a broken copy. Gate: the test passes in CI and shows exit 1
  for the broken copy and 0 for the committed kernel (the item's gate (3)).

Checked bullet, moved from the item:

- **Checked 2026-12-04 @688c99a:** CI's lint job already compiles `kernels.cu` without a GPU
  (`scripts/gen-kernels-ptx.sh --check`); E1.3 has only the broken-kernel proof left.

- **Evidence:** `scripts/ci/tests/gen-kernels-ptx-test.sh`, a step of the lint job (PR #226), runs
  `gen-kernels-ptx.sh --check` on temporary copies. The committed kernel exits 0. A copy with a
  syntax error exits 1 with "compile failed", and a copy that compiles to other PTX exits 1 with
  "is stale". The same three results on the Oracle host with the ARM64 wheel. With a missing
  NVRTC library all three cases fail (exit 2 from the check), so the test cannot pass by skipping.
- **Resolution:** the item's gate (3) is met. E1.4 (the parity job on Modal) is the only open step.

### 2026-12-22: E20.3 dropped; steering decisions (no PR closed a step)

- **Decided 2026-12-22 (owner):** E20.3 is dropped. Its gate runs commands on the WSL host, which is
  gone, and development compute moves to Modal. Step text:

- [E20.3][desk] `docs/PERFORMANCE.md` says that on WSL2 the delivery steps follow the latency of
  the Windows drive under `ext4.vhdx`: about 3 ms more per disk request while Windows' drive
  optimizer runs in a maintenance window (measured 2026-11-28; mkvmerge reads in 128 KB requests,
  so the mux slows most), and how to check it. Gate: the note gives the measurement and commands
  that run as written on the WSL host; the November 2026 episode result names the state it was
  timed in.

- **Kept (owner):** the WS4.10 decision of 2026-12-21 on the advisor's retries.
- **E13 gate:** until this day it compared against `~/mkvdovi-work/rpu-baseline/refactor-e6d63ed/`
  and `p12-1-f4ce701/`, sets that were lost with the Windows PC. It now captures from the parent commit.

### 2026-12-21: WS4.15 one answer per look at effort `high` (no step closed)

- **Owner (2026-12-21):** the advisor takes one answer per look instead of the median of three, at
  effort `high` instead of `low`, on Opus 5.6 (the `opus` alias). No benchmark first.
- **Built:** the median, the spread and the three-answer loop left `look-advisor.py`. The note lost
  `answers` and `spread`, and a kept raw answer is `call-<n>.json`. A run makes at most four calls.
- **WS4.15's gate stays open.** Its 2026-12-10 run used three answers from Opus 5.5 at `low`, so
  the next gate run measures the new setting from scratch.

### 2026-12-21: WS4.10 A failed look step stops and says why (PR #220)

Step:

- [WS4.10][desk] A failed look step stops and says why: `--look FILE` refuses an unusable file,
  the advisor retries, and one command runs analysis, advisor and conversion and asks on a
  failure. Gate: tests red on the parent.

Evidence: these tests failed on the parent's code and pass now: the refusal of a missing or
invalid look file in `mkvdovi/tests/look.rs` (conversion) and `playback_manifest.rs` (manifest);
in `look_advisor.rs` the retries, their limit, the kept sheets and answers, and the messages.
`look_convert.rs` covers the new `scripts/look-advisor/convert-with-look.py` with the real mkvdovi
and a stand-in `claude`. The workspace gate passed. No paid Claude call was made through the new
command.

- **Decided 2026-12-21 (agent, recommended; owner may override):** the advisor's retries count per
  run (at most 6 calls), not per answer (at most 12); a call that ran out of its budget is not
  repeated.

Resolution: a look that cannot be used or advised never turns into `auto` on its own. The owner's
plan is in [`LOOK.md`](LOOK.md) "Decisions for WS4.10 to WS4.14".

### 2026-12-21: WS4.19 C9 check of the look on a TrueHDR upconversion (PR #218)

Step:

- [WS4.19][owner][reassess] C9 playback check on a `rtx-vsr-modal` TrueHDR 4K HDR10 episode
  (`--peak-estimator percentile` with `--look auto` vs `off` and `l3`): confirm whether `auto`
  holds on SDR-to-HDR upconversions or needs a TrueHDR note in `docs/LOOK.md`. Gate: owner's
  verdict in the log. Built 2026-12-21 as a blinded 5-minute clip (owner's choice, not a whole
  episode): Jellyfin collection "WS4.19 TrueHDR look", key in `~/mkvdovi-work/ws4-19-truehdr-2026-12-21/`.

Evidence: a blinded set of three files built 2026-12-21 with mkvdovi 0.10.1 (aa2c622) and
dovi_tool 2.3.4: a 5-minute cut of a 1080p SDR drama episode, upconverted to 3840×1920 HDR10 by
`rtx-vsr-modal` TrueHDR (default settings), measured on a Modal T4 with `--peak-estimator
percentile` (32 s), then converted with `--look off`, `auto` and `l3` from the same measurements.
All three passed `--verify`; their base layers are byte-identical and only the RPUs differ (7552
frames, 84 shots, CM v4.0). Key: Page 1 off, Page 2 auto, Page 3 l3. On this clip `l3` and
`auto` raise the frame-weighted L1 average by 61.6 codes (9.1 to 10.2 nits); `auto` adds L8
power 1753 and saturation 2171 at 100 nits, 1912 and 2143 at 600 nits (2048 neutral).

The owner viewed it the same day through Jellyfin on the Nvidia Shield TV Pro into the LG OLED
C9 (same devices as earlier tests; picture mode, firmware and room light not recorded). All three
pages played as Dolby Vision. The owner's words: "I did not see notable difference between the
three." The owner noted a slight green tint; measured in linear light, the source grade's greys
sit at xy (0.3137, 0.3347) against D65 (0.3127, 0.3290) and TrueHDR keeps them within 0.0002, so
the tint is the source's (owner: an artistic choice). Not covered: whole episodes, brighter
upconversions, other displays.

Resolution: row "all three the same" of the pre-registered table: `auto` does no harm on a
TrueHDR upconversion, so `docs/LOOK.md` gets no TrueHDR note.

### 2026-12-21: E1.2, E19.5 The CI token and the TrueHDR handoff decided (PR #217)

Steps:

- [E1.2][owner] Decide whether CI gets the owner's Modal token as a secret. Gate: the answer, here.
  Answered 2026-12-21 (owner): yes, for analysis PRs only (gate (2) names the paths).

- [E19.5][owner] Decide the `rtx-vsr-modal` HDR10-to-DV handoff (`--peak-estimator percentile`,
  `--look auto`, `--require-gpu`): run inside `rtx-vsr-modal`'s Modal GPU worker or locally after
  download; document in `docs/INSTALLATION.md` once settled. Gate: decision recorded here and in
  `rtx-vsr-modal` F8.1. Needs: E19.3. Decided 2026-12-21 (owner): locally after download, as F8.1
  chose; on the Oracle host the measuring pass goes to Modal through `tools/modal_gpu/mkvdovi_modal.py`
  with `--peak-estimator percentile` (the script refuses `--require-gpu`: it always measures on a GPU).

Evidence: the owner's answers in the session of 2026-12-21. E1.2: yes, for analysis PRs only;
E1's gate (2) now limits the Modal parity job to this repository's PRs that touch a
`cuda-parity` path, so E1.4 may start. E19.5: locally after download, which is the decision
`rtx-vsr-modal` F8.1 recorded on 2026-12-14 (its `ROADMAP.md` F8, "Decided 2026-12-14"); on the
Oracle host the measuring pass runs on Modal. `docs/INSTALLATION.md` names the command. A
5-minute TrueHDR clip took that path for WS4.19: measured on a T4 in 32 s, then converted
locally with `--look off`, `l3` and `auto`, each passing `--verify`.

Also recorded in the PR: the owner's Windows PC is gone. The 62 raw corpus cuts survived on
Google Drive and `rpu-baseline` on the Oracle host; the built corpus, the local-only scoring
branch, the look records and the WS6.8 probe build did not. E19.8's owner part is done, E19.9
and E19.10 rebuild the rest, and WS6.9's metered run waits for a rebuilt probe.

Resolution: E1.2 and E19.5 closed; E1.4 is startable.

### 2026-12-21: WS4.11 View one 8.4 file on the C9 (PR #215)

Step: - [WS4.11][owner][reassess] View one 8.4 file on the C9 (Jellyfin, Shield Pro): L1 average, L3, L8
  power and L8 saturation pulses and a steady control. Gate: the owner reports pulse or steady per
  section. Advance only controls that respond; stop if neither L3 nor L8 does. Nuvio manifests and
  the per-target L8 split come after a response. See [HLG trials](docs/ROADMAP_LOG.md#hlg-trials).

Evidence: the owner viewed the blinded pulse file (HLG trials above) on 2026-12-21 through
Jellyfin on the Nvidia Shield TV Pro into the LG OLED C9, Dolby Vision Cinema, with the Dolby
Vision badge shown. Reported per section, read against the key in
`~/mkvdovi-work/ws4-11-pulse84-2026-12-19/plan.txt`: 1 (L8 saturation) pulse, colours only; 2 (L8
power) pulse, whole picture; 3 (control) steady; 4 (L1 average) pulse, whole picture; 5 (L3
average offset) pulse, whole picture. Not covered: other players and TVs, the 100 and 600-nit
split, L8 slope and mid contrast in 8.4, Nuvio manifest playback.

Resolution: the C9 applies L3 and L8 (power and saturation) in Profile 8.4 RPUs; the HLG grading
steps (WS4.12 onward) may start.

### 2026-12-19: E19.7 User docs lead with Modal (PR #208)

- [E19.7][desk] User docs lead with Modal: `README.md`, `docs/MODAL.md`, installation and CLI docs.
  Gate: every command runs as written; the owner approves the README. Needs: E19.4.
- **Result:** met. `docs/MODAL.md` is the guide; `README.md`, `docs/INSTALLATION.md`,
  `docs/CLI_REFERENCE.md`, `docs/PERFORMANCE.md` and `CONTRIBUTING.md` point to it. The owner approved
  the README on 2026-12-19. The conversion commands ran as written, except `uvx modal token new` (this
  host already has a token) and the release download, which needs v0.10.0.
- **Full-length run:** a 57-minute 4K HDR10 episode (9.43 GB, 81,831 frames): upload 173 s, GPU run 261 s
  on an A10, 663 s to the result files, 1,093 s for the local conversion with `--verify`, $0.103 in
  Modal's billing report.

### 2026-12-19: E19.3, E19.4 One-command conversion through Modal (PR #207)

- [E19.3][desk] `tools/modal_gpu/mkvdovi_modal.py` (the user's own Modal account): upload the file
  to a Volume, run `mkvdovi --measure-only --hwaccel cuda --require-gpu` there, fetch the two files
  beside the input, check them, delete the upload, then convert locally with
  `--require-measurements`. Gate: `tool:modal_gpu` runs the check and cleanup logic against a
  stand-in Modal package. Needs: E19.1, E19.2.
- [E19.4][owner] One paid T4 run (about $0.10, the owner's account) on an HLG file. Gate:
  `mkvdovi --require-measurements` converts without analysis and its RPU equals a local CPU
  run's; upload, T4 and total times in the log. Needs: E19.3.
- **Result:** both gates met. Tests: `tools/modal_gpu/tests/mkvdovi_modal_tests.py`, now in CI's lint job.
- **Changed from the step:** the upload goes to `modal.Volume.ephemeral()`, not to a named Volume with
  a sweep of old files. The script deletes the file itself, and Modal drops the Volume when the process
  stops renewing it, also after a kill. The local `mkvdovi` is asked first (`--measure-only
  --require-measurements`, exit status 66 means measure), so a refused file is never uploaded.
- **Proof runs** (Oracle ARM host, real 4K development cuts; the CPU runs shared the host with other
  work):

  | Input | Upload | GPU, measuring | Total | CPU only |
  |---|---|---|---|---|
  | HLG, 1,550 frames, 0.13 GB | 5 s | A10, 10 s | 49 s | 473 s |
  | HLG, the same file | 1 s | T4, 13 s | 138 s, image build included | 473 s |
  | HDR10, 1,464 frames, 0.40 GB | 7 s | L4, 12 s | 88 s | 366 s |

  The local run started no analysis, and the extracted RPUs equal the CPU runs' byte for byte.

### 2026-12-19: E19.1, E19.2 Measure on one host, convert on another (PR #206)

- [E19.1][gpu] `--require-gpu` on the analyzer and, passed through, on `mkvdovi` (convert and
  `manifest`; an analyzer whose `--help` lacks it is refused): every fallback to CPU analysis or
  software decode (`pipeline/analyze.rs`, `ffmpeg_io.rs`) becomes an error. Gate: tests red on
  the parent: without CUDA the run fails with the GPU error and writes no `.bin`, also under
  `--pre-denoise median3`; mkvdovi passes the flag on; without it nothing changes (the L1 gate
  without `--update`, `scripts/gpu-parity.sh`).
- [E19.2][desk] `mkvdovi --require-measurements`: refuse, naming the reason, instead of analyzing
  when no measurements beside the input validate; warn when a reused sidecar's `analyzer_version`,
  without its ` (+cuda)`, is not mkvdovi's version. `mkvdovi --measure-only`: run the conversion's
  measurement phase, then stop and keep the source (`manifest` refuses HDR10+). New code in its own
  submodule, so `measure.rs` gains call sites only. Gate: tests red on the parent: a wrong-size
  sidecar gives the refusal and no analyzer run; a version mismatch warns, a matching `(+cuda)` one
  does not; a conversion after `--measure-only` runs no analysis.
- **Result:** both gates met. Tests: `mkvdovi/tests/measure_flags.rs`, `hdr10plus_hybrid.rs`,
  `hdr_analyzer_mvp/tests/au_table.rs`, `pipeline/measure_policy.rs`; on a GPU the `cuda_parity.rs` CUDA
  side runs with `--require-gpu`. The L1 gate passes without `--update`, and the parity gate passes on
  Modal.
- **Split conversion:** RPUs equal those of a whole conversion, for HDR10 and for `--mdfix`.
- **Found in review:** a convert-only host without a current analyzer ignored good measurements and
  took the HDR10+ metadata alone or the `l3` look. The sidecar now decides (`sidecar_decides`).
- **Known limit:** reuse compares MediaInfo's frame count, so a cut with the statistics tags of its
  longer original is refused until the tags are removed.

### 2026-12-19: E19.6 The CUDA parity gate on Modal (PR #203)

- **Step:** Run the CUDA parity gate on Modal from a host without a GPU: `scripts/gpu-parity.sh`,
  `tools/modal_gpu/parity.py`. Gate: it passes from the Oracle host, and a deliberately broken kernel
  fails it.
- **Result:** met. `scripts/gpu-parity.sh` uses a local NVIDIA GPU, else sends the git-tracked source
  to a Modal container and runs `scripts/cuda-parity.sh` there unchanged. Exit 2 means that no
  comparison ran.
- **Pass:** from the Oracle host on an NVIDIA L4 (driver 620.70.10, 14 min 54 s including the image
  build) and, on the reviewed code, on a Tesla T4.
- **Broken kernel:** `kernels.cu` line 232 with `1022.0f` for `1023.0f`, PTX regenerated, in a scratch
  copy: exit 1 on a Tesla T4. The HLG sidecars differed by one code in the frame minimum, average
  and peak.
- **Kernel edits without a GPU:** NVRTC 12.6.77's Linux ARM64 wheel writes the committed
  `kernels.ptx` byte for byte, so `scripts/gen-kernels-ptx.sh` runs on the Oracle host.
- **Review finding worth keeping:** Modal's `app.run()` swallows Ctrl-C, so code after the block must
  check that the remote call returned. An interrupted gate had exited 0.
- **Cost:** about $0.26 a run, an estimate from list prices.

### 2026-12-19 Previously completed checks

#### E12: CUDA release binaries

- **Status:** Done. E12.1 (PR #86), E12.2 (PR #136) and E12.3 (PR #165) are in
  [the log](ROADMAP_LOG.md); no step is open. Kept because `release.yml` and
  `scripts/gen-kernels-ptx.sh` cite ROADMAP E12 for the CUDA release build.
- **Plan:** build Linux x64 and Windows x64 with the feature (no toolkit needed at build time;
  macOS already returns an error from `load_cuda_libraries`), smoke-test `--version` for `+cuda`
  and a clean CPU fallback without libcuda. Windows `--features cuda` passed the owner's
  `v0.8.0-rc.1` test on 2026-11-04. The kernel ships as PTX that NVRTC 12.6 compiled ahead of
  time (`analysis/kernels.ptx`, made by `scripts/gen-kernels-ptx.sh`, checked for staleness in
  CI), loaded through the driver's PTX JIT, so users need only the NVIDIA driver (R560 or newer).
  This replaces the 2026-10-17 plan to bundle
  the NVRTC DLLs (owner decision 2026-11-02, after the speakrs write-up on shipping prebuilt PTX).
- **Effect:** NVIDIA release users move from CPU analysis to GPU analysis, mainly for speed (CPU
  `auto` is `accurate` since P1.1); in the CHANGELOG under 0.8.0.
- **Gate:** the release archives report `+cuda` in `--version` and fall back cleanly to the CPU
  without libcuda; the Windows archive runs GPU analysis with only the driver present;
  `v0.8.0-rc.1` tested on the Windows side of the RTX 4070 dev host with the CUDA toolkits hidden
  from `PATH` (Release plan).

#### P8: HLG → Profile 8.4 composer

- **Status:** Core complete. Default bt2100, playback confirmed on an LG OLED C9 (2026-10-13);
  history in [the log](ROADMAP_LOG.md) (2026-10-29). The WS6 `code / 1023` question is
  answered for the C9 (below).
- **Gate:** the WS6 playback test shows that devices apply a mapping that is not the preset
  (priority 1); met for the LG OLED C9 (2026-10-13). Step 1: the same canary test on a second
  device shows that the display applies the RPU composer: dropped 2026-10-17, no second device is
  available (owner); the C9 result stands alone.
- The WS6 `code / 1023` question (WS6.3–WS6.6) is answered for the C9: `code / 1023`, so the
  bt2100 fit stays (WS6.6 canary, 2026-10-29). A second device stays a non-blocking note: test one
  if it becomes available.

### 2026-12-16: WS4.7 Review look changes at Tier 2 (PR #196)

Step text:

- [WS4.7][desk] Add `mkvdovi/src/look/**` to Tier 2 paths and `highRisk`. Gate: `panel-trigger`.

Evidence:

- `panel-trigger` (`.claude/workflows/tests/pre-pr-panel-trigger-test.sh`) passes with three new
  boundary cases: a nested look module is high-risk; `mkvdovi/src/lookalike/` and
  `mkvdovi/src/look.rs` are not. A look change alone does not make a diff hard.
- `gemini-harness` (74 tests) and the workspace gate pass; CI on PR #196.

Resolution: `.claude/workflow.md` "## Tier 2 paths" and the `riskPaths` of
`.claude/workflows/pre-pr-panel.js` both list `mkvdovi/src/look/**`. Review P2 note: a future
`look.rs` module root would not match; the case that asserts it is not high-risk would then change.

### 2026-12-10: WS4.15 the colourist advisor built, gate not met (no step closed)

- **Built:** the colourist brief (`auto` shown as one dark episode's look, not a starting point),
  the owner's limits in `scripts/look-advisor/bounds.json`, a lifted twin of each dark sheet
  (light below 30 nits five times brighter), and the median of three answers with every answer
  and the spread in the note. A failed call or a refused answer of the three writes no look file.
- **Gate run** (Opus at `low`, two advisor runs of three answers per title, USD 0.81 in total):
  Mrs Davis (955 shots), a bright dusty desert cut (28 shots) and a vivid animation cut (21
  shots) from the development corpus. Distance = the largest trim-code difference. Two runs of
  one title differ by 19 to 69 codes; title pairs by 41 to 104 (Mrs Davis and desert), 61 to 104
  (Mrs Davis and animation), 20 to 66 (desert and animation). Not met. Measured on the trims each
  title's own shots get, the same: runs 19 to 69, pairs from 20. Both bright cuts got a small
  lift and near-neutral saturation, with reasons that name each title's palette.
- **Owner (2026-12-10):** merge the code, keep WS4.15 open, and restate its gate on the trims of
  each title's own shots (the old measure also counted dark controls that act on no shot of a
  bright title). WS4.16 stays blocked on WS4.15.

### 2026-12-10: WS4 the advisor as the per-title colourist (no step closed)

- **Owner (2026-12-10):** the look advisor works as the colourist of each title; `auto` holds one
  title's sizes and is not the reference. The advisor's limits become a safety net (gamma -0.15
  to +0.40, saturation -0.15 to +0.25, `full_at_nits` 1 to 20, `none_at_nits` 10 to 100), in
  place of `auto` ± 0.12 and ± 0.08. All four tuning ideas go on the roadmap, and a look per
  sequence of shots after the viewing test.
- **New steps:** WS4.15 (the colourist's brief, the limits, a shadow view of the dark sheets, the
  median of three answers), WS4.16 (blinded A/B of `off`, `auto` and the advised look on a second
  title), WS4.17 (the owner's verdicts in the prompt), WS4.18 (look file version 2, a look per
  sequence). WS4.5 loses its second-title A/B to WS4.16 and gains the review of advised looks.
  The plan is in [`docs/LOOK.md`](LOOK.md) "Decisions for WS4.15 to WS4.18".
- **Moved out of `ROADMAP.md` for its byte budget**, verbatim:

From P14 (per-shot dynamic contrast):

- **Decided 2026-12-03 (owner):** P14 is its own priority, 10: after research, before FEL.
- **Prototype input:** per-shot 1024-code Y histograms of every uncropped frame scaled to 1080p,
  and a P8.1 source RPU whose reshaping is the identity on every frame (it refuses any other).
  Its thresholds and measurements hold for that input only.

From P16 (library and player integration):

- **Decided 2026-12-03 (owner):** priority 13 stays last; the Focus pulls a step forward when
  the fork asks.
- **Decided 2026-11-17 (owner):** P16.8's gate is the one in its step line.

From E12 (CUDA release binaries):

- **Decided 2026-11-18 (owner):** E12.2's sidecar v7 changed no field, so it does not restart the
  1.0.0 "unchanged for one minor cycle" clock (Release plan).

From E13 (module size refactor):

- **Decided 2026-11-17 (owner):** E13.19 splits now. The local `feat/dev-corpus` branch changes no
  file under `tools/l1_diff`; `main` is merged into it after the move.

### 2026-12-10: WS4 look failure handling, HLG steps and an advisor model test (no step closed)

- **Owner (2026-12-10):** a failed look step must not pass silently; the user is told and can fix
  it before the conversion goes on. HLG gets the look workflow. Steps WS4.10 (failure handling) and
  WS4.11 to WS4.14 (HLG: pulse test, light level, `--look` for 8.4 with an A/B, advisor) are open.
  The agent builds the pulse and A/B files and the owner views them. The plan is in
  [`docs/LOOK.md`](LOOK.md) "Decisions for WS4.10 to WS4.14".
- **Advisor model test:** Opus and Fable at low, medium, high and xhigh, twice each, on the A/B
  title's sheets. All 16 answers were valid and near `auto` (at most 62 trim codes away); two runs
  of one row differ as much as two rows do, so the test ranks no model. Cost per run USD 0.20
  (Opus low) to 0.88 (Fable xhigh), USD 7.11 in total. The default stays Opus at `low`; table in
  `docs/LOOK.md` "Models and effort levels". Evidence outside the repo, in the owner's work
  directory.
- **Moved out of `ROADMAP.md` for its byte budget:** WS4's two "Decided" bullets (2026-12-08,
  2026-12-09). They are in `docs/LOOK.md` ("Decisions for WS4.8", "Decisions for WS4.10 to
  WS4.14"). WS4.5 lost its `Needs: WS4.3`, a closed step.

### 2026-12-09: WS4.9 Look manifests from CM v2.9 Dolby Vision files (PR #189)

Step text:

- [WS4.9][desk] `mkvdovi manifest` admits a labelled Profile 8.1 (compatibility ID 1) or Profile 7
  input whose RPUs are CM v2.9, measures its HDR10 base layer and writes the ordinary `--look auto`
  manifest, so the NuvioTV fork can lift the colorist's L1 with the look (fork DV8.5 to DV8.7; plan in
  the fork's `docs/dv-conversion/CM29_LOOK_PLAN.md`). Refusals exit 65 with one reason line: no
  container DV record, CM v4.0 RPUs, Profile 5, `--look off`. `dovi_rpu_builder` is untouched. First
  check: direct analysis of the DV file gives the same L1 as its extracted base layer; stop if not.
  Gate: on `p8_clip` and `profile7_mel_source`, `shots`, `look` and `rpu` equal the RPU-stripped
  twin's and every packet passes `AuMatcher`; the refusals exit 65; a fixture test pins
  `written + look.shots.l3.avg[i] − shots.avg[i] = avg_target(m) − m`, and `PLAYBACK_MANIFEST.md`
  states it.

Evidence:

- First check (builder): a Dolby Vision MKV and its RPU-stripped twin give byte-identical
  measurements and equal per-shot L1 on Profile 8.1, Profile 7 MEL, and MEL with 104 enhancement
  layer NAL units (software decode, FFmpeg 9.1, downscale and sample rate 1/1 and 2/1). The
  plan's premise that `--mdfix` measures an extracted base layer was stale: it already analyses
  the container.
- Gate: `mkvdovi/tests/playback_manifest_dv.rs` (Profile 8.1, Profile 7 MEL and FEL twin checks
  with `AuMatcher` on every packet; final refusals for CM v4.0, Profile 5, unlabelled Profile 8.1
  and Profile 5, `--look off`, `--cm-version v29`, `--rpu`; a run without a look before the
  analyzer capability check) and
  `a_manifest_l3_average_carries_the_written_average_to_the_looks_target` (`dolby_vision.rs`, on
  the fork's `hdr10_81_look` fixture: shot 0 lift 248, shot 1 lift 0). fmt, workspace clippy,
  `scripts/ci/test-gate.sh` (7 allowed skips); CI on PR #189.
- Not tested: NVDEC decode of such files on the Modal worker (FFmpeg 6.1), and a real title. Both
  move to the add-on's H1.28 gate. Labelled files with RPUs only in BlockAdditional, and Profile 7
  files with two video tracks, still exit 1 on every run (add-on H1.28 scope).

Resolution: `mkvdovi manifest` writes the ordinary look manifest for labelled Profile 8.1 and
Profile 7 CM v2.9 files, and refuses the rest with exit status 65.

### 2026-12-08: WS4.4 Look advisor outside the binaries (PR #187)

Step text:

- [WS4.4][desk] Look advisor outside the binaries: contact sheets, headless Claude, a look file.
  Gate: a missing or invalid file falls back to `auto` with a warning. Needs: WS4.3.

Evidence:

- Gate: `a_missing_or_invalid_look_file_warns_and_converts_with_auto` (`mkvdovi/tests/look.rs`)
  and `a_missing_or_invalid_look_file_gives_the_manifest_auto` (`mkvdovi/tests/playback_manifest.rs`):
  a missing path, an empty, truncated, version 2, out-of-range or unknown-field file warns
  "using --look auto" and gives the same RPUs and record as `--look auto`. Both pass on the parent
  too; mkvdovi's code is unchanged.
- The advisor: `scripts/look-advisor/look-advisor.py` (stdlib Python, ffmpeg sheets, one
  `claude -p` at Opus/low with only the Read tool), `bounds.json`, `prompt.txt`;
  `mkvdovi/tests/look_advisor.rs` with a fake `claude`, and `mkvdovi/src/look/advisor_tests.rs`
  (bounds corners through `look::file::parse`, the copied constants against mkvdovi's).
- Live run, 2026-12-08: one dev-corpus cut, 16 shots on 2 sheets, exit 0 in 21 s, USD 0.088; Claude
  kept auto's gammas and halved the saturation for a muted grade. Kept outside the repo in
  `~/mkvdovi-work/ws4-4-live/RESULT.md`.
- Gate: fmt, workspace clippy, `scripts/ci/test-gate.sh` (7 allowed skips); CI on PR #187.
- Review: the pre-PR panel (four Opus lenses) found one P3 (the copied constants; now a test).
  CodeRabbit and the Neon extra pass raised 10 P1s (an `--out` of `.`, a partial overwrite, an
  output in the sheet folder, a relative `claude`, an unmakeable sheet folder, range keywords in
  the schema, huge JSON integers, three wording fixes); all fixed with a red test or a cited text fix.
- Decided 2026-12-08 (owner): the plan as written, built by `opus-professor`; bounds gamma ±0.12
  and saturation ±0.08 around `auto`, knees 2..15 and 15..60 nits; one paid live run; no
  `mkvdovi` flag or `look-check` subcommand; `--quiet` unchanged.

Resolution: the advisor exists outside the binaries; mkvdovi's fallback to `auto` is pinned by tests.

### 2026-12-08: WS4.8 The manifest carries the look (PR #186)

Step text:

- [WS4.8][desk] The manifest carries the look: `mkvdovi manifest --look` (default `auto`) adds
  per-shot L3, L8, L2 as an optional `look` key in version 1. Gate: manifest RPUs equal
  `mkvdovi --look` byte for byte; `off` and HLG unchanged; the fork's pin `eb727a0` still parses.

Evidence:

- Parity: `the_look_matches_the_conversion_for_auto_l3_and_a_look_file`
  (`mkvdovi/tests/playback_manifest.rs`): for `auto`, `l3` and a look file, every AU's RPU built
  from the manifest equals the RPU of `mkvdovi --look <same> --keep-source`, byte for byte.
- Unchanged: `cmp` of the parent's (`8b11d1c`) and the branch's binaries on the same clips gives
  identical manifests for PQ with `--look off` and for HLG at the default.
- The reader in shipped NuvioTV APKs (`dovi_rpu_builder` at `eb727a0`) parses a look manifest to
  the same struct as its `--look off` twin and builds the same L1-only RPU on 48 of 48 AUs. The
  check is kept in `~/mkvdovi-work/ws48-compat`
  (`cargo run --release -- manifests/pq.dvmanifest.json manifests/pq.auto.dvmanifest.json pq.packets.json`,
  output in `result.txt`).
- Gate: fmt, workspace clippy, `scripts/ci/test-gate.sh` (988 passed, 7 allowed skips),
  `tool:rpu_builder_check`; CI on PR #186.
- Review: the pre-PR panel (four Opus lenses, Fable) found four P3s. The look record gained an
  `origin` field and P16.6 names the version 2 L3 question; the old-reader check stays outside
  the gate. CodeRabbit and the Neon extra pass: LGTM.
- Decided 2026-12-08 (owner): the manifest gets the look, reversing WS4.3's "manifest stays at
  `--look off`"; existing manifests are not made again; the fork applies a carried look with a
  hidden debug switch to turn it off. Agent: an additive key in version 1, not a version 2, so
  shipped players keep writing L1 only; every shot carries the same blocks.

Resolution: `dovi_rpu_builder::manifest` parses, validates and writes an optional `look` key
(`PlaybackManifest::shot_trims`), and `mkvdovi manifest --look` writes it through the
conversion's own look phase. The fork's DV4 step and the add-on's pin bump use it next.

### 2026-12-08: WS4.3 `mkvdovi --look` for generated 8.1 RPUs (PR #185)

Step text:

- [WS4.3][corpus] `mkvdovi --look <auto|l3|off|FILE>` for generated 8.1 RPUs, default `auto`,
  with `--verify`, the resume fingerprint, a conversion record per file and the PROVENANCE
  sentence. Gate: tests red on the parent; the A/B title's plan reproduced within 2 codes;
  `--look off` keeps every RPU baseline byte-identical. Needs: WS4.1, WS4.2.

Evidence:

- Red on the parent: `mkvdovi/tests/look.rs` in a worktree at 3599021 fails 4 of 4, three on the
  unknown `--look` flag and the default test on its missing "Look auto:" line.
- A/B title (955 shots, local), with the three-part criterion the owner set (`LOOK.md`,
  "Decisions for WS4.3"): `--look l3` and `--look auto` match the plan's written L1 and L3 on
  955 of 955 shots; `auto`'s L8 and L2 codes are within 2 on 891 of 955 (largest difference 40,
  the experiment's 480x270 brightness); a port of the experiment's planner fed the same sidecar
  v9 light gives equal codes on 955 of 955. `--verify` passed on all 79,744 frames.
- `--look off`: `scripts/rpu-baseline.sh compare --require-identical-l1` and `cmp RPU.bin` equal
  on all 16 inputs against `p12-1-f4ce701/`. The runner exits 1 only on own-log lines from earlier
  work (sidecar v9, the in-process injector).
- Gate: fmt, workspace clippy, `scripts/ci/test-gate.sh` (974 passed, 7 allowed skips); CI on
  PR #185.
- Review: pre-PR panel (four Opus lenses, Fable) found no P0/P1; its P2/P3 findings were fixed or
  deferred to WS4.7. CodeRabbit and the Neon extra pass: LGTM.
- Decided 2026-12-08 (agent, recommended; owner may override): middle-frame APL, not the scene
  mean; CM v4.0 only; near-black shots as viewed; an analyzer without light levels gives `l3`
  under the default. Owner: three-part gate criterion; manifest stays `--look off`; record beside
  the output or in `MKVDOVI_RECORD_DIR`; the look ships in v0.10.0.

Resolution: `mkvdovi/src/look/` plans per-shot L3, L8 and L2 trims from sidecar v9 and the
generator's own L1 clamp; `--look auto` is the default for HDR10 and HDR10+ conversions, with a
resume token, a `--verify` check per frame and a `.look.json` record per conversion.

### 2026-12-08: WS4.2 Sidecar v9: each scene's mean light level (PR #183)

Step text:

- [WS4.2][gpu] Sidecar v9: each scene's mean light level, on all three sides. Gate:
  `scripts/cuda-parity.sh`; an older sidecar re-analyses with a warning.

Evidence:

- `scripts/cuda-parity.sh` PASS on an RTX 4070 at the reviewed head (CPU and CUDA `.bin` bytes
  and sidecars, light levels included); `luminance_nits` bit equality on odd crops, planar and
  P010, in `reduced_set_on_the_gpu_matches_the_cpu_on_odd_crops`. L1 regression gate passed
  without `--update`.
- Re-analysis: `a_sidecar_before_v9_is_re_analyzed_only_when_luminance_is_needed` (metadata) and
  `measurements_before_sidecar_v9_are_re_analyzed_when_luminance_is_needed` (pipeline);
  `find_reusable_measurements` prints "cannot be reused" and re-runs the analysis.
- One dev-corpus clip (1,443 frames), parent against new: `.bin` byte-identical on CPU and CUDA,
  sidecars equal apart from the version and the new fields; the A/B title (79,744 frames, CUDA)
  too.
- Cost: CUDA `--no-crop` 340/351 fps before, 350/347 after; CPU analysis stage 36.3/36.0 fps
  before, 28.6/28.9 after (about 23% slower). WS4.6 cuts it (owner, 2026-12-08).
- For WS4.3: against the experiment's APL, the middle frame's light level keeps the look's trim
  codes within 2 on 891 of 955 shots, the scene mean on 736. The residue is the experiment's
  480x270 PQ downscale.
- Review: pre-PR panel no confirmed finding (one P3 refuted, kept as a WS4.3 recheck); CodeRabbit
  and the Neon extra pass LGTM.

Resolution: the analyzer sums each pixel's linear-light BT.2020 luminance in 32.32 fixed point on
CPU and CUDA alike and writes `frames.luminance_nits` and `scenes[].mean_luminance_nits` for PQ
input (HLG omits both). mkvdovi and `l1_diff` read v9; mkvdovi re-analyses a pre-v9 sidecar only
when a run needs the light level (owner, 2026-12-08).

### 2026-12-07: WS4.1 `dovi_rpu_builder` writes per-shot L3, L8 and L2 trims (PR #182)

Step text:

- [WS4.1][desk] `dovi_rpu_builder` writes per-shot L3, L8 and L2 trims (`extra.json` and the
  in-process builders). Gate: `rpu_builder_check` byte-identical to `dovi_tool generate` with them.

Evidence:

- New `dovi_tool` 2.3.4 fixtures `p81_v40_trims`, `p81_v29_trims` and `p84_preset_trims`
  (`make_fixtures.sh` left the nine existing ones byte-identical); `dovi_tool_fixtures.rs` and the
  live `dovi_tool_live.rs` compare the builder with them, and `tools/rpu_builder_check`'s trims grid
  (54 cells: 8.1 and 8.4 preset, four CM configurations, eight trim variants, each a trims shot then
  a plain one) compares `extra_json` read as `dovi_tool` reads it with `shot_with_trims`.
- mkvdovi passes no trims: 16 RPU-baseline inputs captured at 126deec match `p12-1-f4ce701` in
  `rpu-baseline compare --require-identical-l1` and `cmp` of `RPU.bin` (local evidence
  `~/mkvdovi-work/rpu-baseline/ws4-1/`).
- Cold review round 1: CodeRabbit and the Neon extra pass, both LGTM. The pre-PR panel found one
  P3 (an L8 on a non-preset target display was accepted); fixed by sharing
  `is_preset_target_display` with mkvdovi `--verify`.

Resolution: `ShotTrims` (raw L3, L8 and L2 codes) goes into `ExtraShot::trims` and
`RpuBuilder::shot_with_trims` through one checked conversion; bad trims are refused, never clamped,
and `RpuParams::extra_json` returns a `Result`.

### 2026-12-07: WS4 trims on the C9, a CM v4.0 reference and a blinded look test (no step closed)

Request (owner): generate the levels an HDR10 conversion leaves neutral, with a best guess for the
artistic ones. All work ran outside the repo; nothing in the binaries changed.

Pulse round 2 (nine 30 s files over the WS6.10 pattern, built from `dovi_rpu_builder` at e121287
with dovi_tool 2.3.4; Plex on the Shield TV Pro, LG OLED C9, Dolby Vision Cinema, DV on every
file). The owner's words: L8 slope at 600 nits "pulse, brightness pumped"; L3 average offset
(+900 codes) "pulse, brightness pumped"; L1 max "pulse, white brightness pumped"; L8 saturation
gain on all targets "pulse, colors pumped a bit"; L8 slope at 100 nits "pulse, brightness pumped";
L2 slope on all targets in a CM v2.9 RPU "pulse, brightness pumped"; L8 slope at 1000 nits
"steady, no visible change"; L8 mid contrast "pulse, grey scaled pumped brightness/contrast". The
control was not reported. Reading: the C9 applies L8 and L3 when the RPU carries L254 and L2 when
it does not. WS6.11's steady L2 files were CM v4.0 RPUs without L8, so its resolution "ignores
per-scene L2 trims" holds only for L2 inside a CM v4.0 RPU.

Retail trims: in 18 CM v2.9 cuts (9 titles, 266 shots) a leave-one-title-out linear model on L1
predicts the 100-nit L2 worse than neutral (slope RMS 373 against 345 codes, power 490 against
435, saturation 384 against 271); the mean of the other titles gives 306, 393 and 336. One retail
CM v4.0 episode (424 shots) has L8 at 100 nits only, nearly constant, L1 on the floors and the
difference in L3; its L1 + L3 average is `0.51 × mean + 595` of the analyzer's mean (r = 0.967).
Numbers and the table: [`LOOK.md`](LOOK.md).

Blinded comparison: one HDR10 episode (955 shots), three scenes, five versions over one video
stream (0.9.0 output; L3 from the measured values; L3 with the retail-like average; that plus a
look; that plus a stronger lift), 15 files in scrambled order. Each file's video is identical
within a scene and its RPU is a contiguous slice of the full-episode RPU. The owner: the version
with the retail-like L3 and the look "provided best results, clearly. This should be our
default"; the L3-only version is the fallback. The order of the other three was not reported.

Decisions (owner): the look is a built-in formula with an optional headless-Claude advisor that
writes a look file; the fitted average constants go in with a PROVENANCE sentence; conversions
keep records for a weekly review. WS4 is open with steps WS4.1 to WS4.5 and leads the Focus.

### 2026-12-04: WS0.1 Grow the corpus: the WS8 synthetic cases in the CI L1 gate (PR #176)

Step text:

- [WS0.1][desk] Grow the corpus: the WS8 synthetic cases in the CI L1 gate (this step also covers
  the former E1 step 1, which had the same gate; feeds WS6). Gate: the item gate (the CI L1 gate
  covers the WS8 synthetic cases (grain on highlights, a flash, a fade, an aspect-ratio change),
  each with committed references). Needs: WS8.1 (code).

Evidence:

- `scripts/ci/l1-regression-gate.sh` runs four cases from `tools/l1_diff/corpus/make_corpus.py
  --case`: the six-shot clip as PQ and HLG (fade-in shot 4, one-frame flash shot 5; its bytes and
  references unchanged, `scripts/cuda-parity.sh` still pins its 242 frames), `aspect` (a 2.39:1 then
  a 1.85:1 letterbox, PQ) and `highlight` (the WS8.1 highlights of
  `scripts/corpus/make_highlight_pair.py` on grainy grey, PQ). New references:
  `tools/l1_diff/corpus/{aspect,highlight}.{reference.csv,scenes.txt}`.
- Aspect clip: 2 crop modes, modal support 4/7, the union 320x172 committed, so a modal-only vote,
  the union and a detector that finds no bars give different L1. Scene cuts: pq 5/5, hlg 5/5,
  aspect 1/1, highlight 0/0. Highlight peaks span 3496 to 3538 codes.
- The gate passes in check mode; an aspect reference shifted by 3 codes fails it (bias -1.68, error
  3.00). Contract gate (fmt, clippy, `scripts/ci/test-gate.sh`) passed; CI on PR #176.

Resolution: the WS0 gate is met. Open for the owner: `scripts/corpus/make_highlight_pair.py` is not
in the local `l1-regression` trigger paths (`.claude/workflow.md`, `pre-pr-panel.js`); CI runs the
gate on every code PR.

### 2026-12-03: P10.3 Decide whether to write L1 in-process (PR #171)

Step text:

- [P10.3][corpus] Decide whether to write L1 in-process so sub-100-nit maxima reach the RPU (the
  minimum is P10.5); raising the average floor to 1229 is not planned. Gate: the WS7 simulator
  shows that unclamped L1 is better (owner, 2026-10-17: WS7 first, no playback test). Needs: WS7.1.
  Outcome (owner, 2026-12-03): not met; P10.3 closes and the generator's 100-nit max floor stays.

Evidence:

- `tools/display_sim` (libplacebo 7.387.0; spline, st2094-10, bt2390) on three development cuts
  analysed with `hdr_analyzer_mvp` 0.9.0+cuda `--dump-pq-hist`: per-frame measured L1
  (`l1_diff --export-reference`) against the same L1 with max raised to 2081 codes. 2,446 of
  5,738 frames measure below 2081. Displayed light moves by at most 0.08% per frame (run: 0.03%)
  on 100-, 600- and 1000-nit panels. Per-frame L1 is a lower bound on the per-scene max, so
  delivered scenes have fewer sub-2081 values.
- Synthetic sweep (shots peaking at 10 to 99 nits): -0.06% light on a 100-nit panel (spline,
  st2094-10), 0 on bt2390 and on 600 and 1000 nits. On a 48-nit panel, which no Dolby Vision TV
  has, -13% light and up to -38% at the peak: the renderer raises the input peak to the panel
  peak (`tools/display_sim/src/tm_shim.c:132`), so the floor shows only below 100 nits.
- With every generator clamp (min 12, max 2081, avg 819) the worst frame moves +15.7% (spline,
  100-nit panel; +1.7% on 600 nits): the 819 avg floor causes it. Retail RPU averages sit at 819
  on most shots ([`CM_ANALYZE_PARITY.md`](CM_ANALYZE_PARITY.md)), so no step opens.
- Local evidence: `~/mkvdovi-work/p10-3-2026-12-03/RESULT.md`.

- **Checked 2026-12-03 @c0902f8:** P10.3's gate is not met. On three development cuts (2,446 of
  5,738 frames below 2081 codes), raising L1 max to 2081 moves displayed light by at most 0.08% per
  frame on all curves and 100/600/1000-nit panels; it shows only on panels below 100 nits, which no
  Dolby Vision TV has (`tm_shim.c:132`). The 819 avg floor shows (up to +15.7%, spline, 100 nits),
  but retail RPU averages sit at 819 on most shots, so no step.

Owner decision (2026-12-03): the gate is not met; close P10.3 and keep the generator's 100-nit
max floor.

Resolution: `dovi_tool generate` keeps writing L1; `docs/CM_ANALYZE_PARITY.md` records the result.
Open in P10: P10.5.

### 2026-11-27: E12.3 Make the hue bin match between CPU and CUDA (PR #165)

Step text:

- [E12.3][gpu] Make the hue bin match between CPU and CUDA for every chroma pair (for example one
  integer lookup table both sides index). Gate: a test over all 2^20 centred chroma pairs, CPU
  against the kernel's formula, with 0 mismatches; `scripts/cuda-parity.sh` passes; the L1
  regression gate passes without `--update`.

- **Defect (found 2026-11-02, E12.1 research):** the GPU hue bin (f32 `atan2f`,
  `analysis/kernels.cu:513-517`) and the CPU one (f64, `analysis/histogram.rs:304-308`) differ for
  2 of the 2^20 centred chroma pairs, (254, −109) and (508, −218): CPU bin 28, GPU bin 29, within
  f32 rounding of the 336.77° bin edge (both NVRTC 12.6 and 13.1). The hue histogram is in the
  `.bin`, not in L1; `scripts/cuda-parity.sh` passes because its clips never hit those pairs.

Evidence:

- `analysis::gpu::tests::every_chroma_pair_gets_the_same_hue_bin_on_the_gpu_and_the_cpu`, run by
  `scripts/cuda-parity.sh` (PASS on the RTX 4070 host): one 2048x2048 frame that holds every
  10-bit chroma pair once, plus every row and every column of the table as 2-pixel strips, GPU
  against CPU bit for bit. The codes are a per-axis bijection of the coordinates. It fails on
  main's kernel (bins 28 and 29), and it fails on a transposed-index mutant and on a mutant
  that looks the table up by position. It compares histograms, not each pair's bin, but every row
  and every column of the table must agree.
- `analysis::histogram::tests::the_hue_histogram_bins_an_asymmetric_frame_as_worked_out_by_hand`
  pins the CPU lookup without CUDA; a transposed CPU lookup fails it.
- CPU unchanged: on two 4K HDR10 cuts the CPU `.bin` of main (0.9.0) and of the branch are
  byte-identical. The L1 regression gate passes without `--update`; CI on PR #165 green.

Resolution: both backends index one 1 MiB table, `analysis::histogram::hue_lut()`, built from the
CPU's f64 formula; CUDA hue histograms now match the CPU.

### 2026-11-27: WS1.7 Pass an opt-in --peak-estimator from mkvdovi (PR #164)

Step text:

- [WS1.7] Pass an opt-in `--peak-estimator` (st2094-10, percentile) from mkvdovi to a fresh
  analysis; default max unchanged. Gate: real-file tests of the reuse rule and the refusals.

Evidence:

- Why: on an RTX-upconverted 4K HDR10 episode, three scene cuts read scene max 2971–3347 PQ codes
  with `max`, 2878–3005 with `st2094-10` and 2763–2792 with `percentile` (99.99), against a
  picture whose 99.99th pixel percentile is about 2771 (pixels above 500 nits: 0.001–0.004%).
- `mkvdovi/tests/peak_estimator.rs`: a default run records `max`; `percentile` then re-analyzes
  and records `percentile`; a second `percentile` run reuses the measurements. `st2094-10` on HLG
  and with `--analysis-quality balanced` is refused with no temp dir. `--mdfix` on a Profile 8.1
  clip measures with `percentile`; the test fails without the pass-through in `rebuild_profile8`.
- Unit tests in `mkvdovi/src/pipeline/tests.rs`: the default adds no analyzer flag and keeps the
  resume fingerprint; a percentile sidecar counts only at 99.99; a fresh sidecar of another
  estimator is refused; hybrid HDR10+ takes only `max`.
- `scripts/ci/test-gate.sh` at `8911354` and CI on PR #164 green.

Resolution: `mkvdovi --peak-estimator <max|st2094-10|percentile>` reaches every fresh analysis;
the default stays `max`, so the WS1 gate still governs a default change.

### 2026-11-27: P6.3 Check a Profile 8 record against its RPU (PR #163)

Step text:

- [P6.3][corpus] Check a Profile 8 record against its RPU: route by the RPU on a mismatch, as
  Profile 7 does, and refuse compatibility ID 0 or 2 (8.2, SDR base) by name before temp work.
  Gate: fixture tests on both sides; RPU baselines byte-identical.

- **Checked 2026-11-25 @c8a9b4f:** P6.2's anchors hold (`static_metadata.rs:195`,
  `pipeline/hdr10plus.rs:109`, `pipeline/hybrid.rs:361`); the sampled L6 moved to
  `pipeline/measure.rs:172` in E13.14. For P6.3: `check_hdr_format` returns `DolbyVisionP8` from
  the MediaInfo text alone, before any RPU is read (`mkvdovi/src/metadata/format.rs:55`), so its
  tests need a record that contradicts the RPU, not only the post-mux `--verify` check.

Evidence:

- `mkvdovi/tests/p8_record.rs`: a real 8.2 clip (BT.709 VUI, so mkvmerge writes ID 2) is refused
  by name before any temp work, also under `--mdfix`; a real 8.1 clip passes; a Profile 8.2
  record over a Profile 7 MEL RPU is refused before temp work; an ID 2 record on a stream tagged
  HLG in the container is refused as a contradiction, not as SDR.
- `metadata::tests::a_profile_8_record_over_a_profile_7_rpu_takes_the_rpus_path`: real Profile 7
  MEL and FEL clips whose record's profile bits are patched to 8 (no muxer writes such a record)
  route as MEL and FEL. Each test fails on a mutant without its rule.
- Corpus: 19 cases captured with main (`d19a8b8`) and with the branch: every RPU cmp-identical,
  `rpu-baseline compare --require-identical-l1` clean; only the Profile 8 source under `--mdfix`
  logs the new RPU probe.

Resolution: for a Profile 8 record the RPU decides, as for Profile 7, with a warning naming both;
a Profile 8 record with compatibility ID 0 or 2 is refused by name before any temp work (an FEL
RPU under a Profile 8 record is now refused, and an 8.2 file is no longer rebuilt as 8.1).

### 2026-11-27: E20.1 Inject the RPU in process from an ffmpeg pipe (PR #162)

Step text:

- [E20.1] Inject the RPU in process from an ffmpeg pipe, byte-identical to `dovi_tool inject-rpu`
  2.3.4, so no full-size `BL.hevc` is written; `--dovi-inject external` keeps the old path.
  Gate: cmp-identical output on the test clips and a real episode; per-step wall time reported.

Found on 2026-11-26: the delivery steps of a 99,175-frame 4K HDR10 episode (9.4 GB) took about
12 minutes against 3 minutes of CUDA analysis. Profiling showed `dovi_tool inject-rpu` I/O-bound
(171 s wall, 24 s user CPU; its O(n²) frame lookup is not the cause), with the full-size `BL.hevc`
write and its two re-reads as the cost. Plan: Fable (`fable-planner`), approved by the owner;
built by `opus-professor`; owner decisions: an `RPU.bin` the in-process path cannot read falls
back to `dovi_tool inject-rpu` with a warning, `mkvdovi/src/inject/**` is a Tier 2 path (#158).

Evidence:

- `mkvdovi/src/inject/tests/equivalence.rs`: 12 cases against dovi_tool 2.3.4 (open and closed
  GOP, RASL cuts, POC wrap, IDR resets, concatenated streams, AUD and repeated headers, four
  slices with suffix SEI, EOS/EOB with mixed start codes, HDR10+ SEI, HLG with the VUI edit, input
  with RPUs, RPUs shorter and longer); `mkvdovi/tests/inject_equivalence.rs`: HDR10, HDR10+ and
  HLG with both composers convert to the same stream in both modes.
- The episode: `real_stream_matches_reference` from the MKV pipe and from `BL.hevc`, 9,411,896,373
  bytes identical to dovi_tool's output.
- Idle-host timing, four conversions alternating the modes, identical video SHA-256: base layer
  plus injection 59 s and 68 s in process against 1 min 45 s and 2 min 33 s; the whole conversion
  3 min 15 s and 3 min 21 s against 3 min 50 s and 4 min 46 s (`docs/PERFORMANCE.md`).
- Gates: the test gate, fmt, clippy and CUDA clippy, the L1 gate, `scripts/cuda-parity.sh` PASS,
  `cargo deny`, `cargo audit`; CI on the PR. The cold review's two findings (a hang when the
  parser panics in a build that unwinds, progress counted only per full chunk) were fixed with
  red-first tests.

Resolution: `mkvdovi/src/inject/` writes the RPU into ffmpeg's raw HEVC in two passes over a pipe
with an O(1) frame index, so no full-size `BL.hevc` is written; `--dovi-inject external` keeps
the previous path for one release.

### 2026-11-27: E9.1 Restrict `--pre-denoise` to `off` and `median3` (PR #160)

Step text:

- [E9.1][gpu] Restrict the values to `off` and `median3`. Gate: the item gate.

Evidence: `hdr_analyzer_mvp/src/cli.rs` `cli::tests::pre_denoise_accepts_only_off_and_median3`
(fails without the `value_parser`); gates: the test gate, fmt, clippy and CUDA clippy, the L1
regression gate, `scripts/cuda-parity.sh` PASS; CI on the PR. No script, tool or mkvdovi code
passes another value.

Resolution: clap accepts `off` and `median3` and refuses any other value with the valid list;
`nlmeans`, which the help used to name, did nothing.

### E9: `--pre-denoise` values (moved from the roadmap)

- **Status:** Open. Only `median3` works, other values do nothing; history in
  [the log](ROADMAP_LOG.md) (2026-10-29). Open: E9.1.
- **Gate:** a unit test for the option (priority 4).
- [E9.1][gpu] Restrict the values to `off` and `median3`. Gate: the item gate.

### 2026-11-27: E8.1 One shared bin-edge function for writer and readers (PR #159)

Step text:

- [E8.1][gpu] One shared bin-edge function for writer and readers, with a round-trip test. Gate:
  the item gate.

- **Checked 2026-11-01 @4e55715:** `find_highlight_knee_nits` feeds the optimizer's `target_nits`
  on every default run (`optimizer.rs:152`), so the fix changes the default `.bin`. CUDA parity
  (`cuda_parity.rs:94`) and the L1 gate (`scripts/ci/l1-regression-gate.sh:76`) both pass
  `--disable-optimizer`, so a round-trip and optimizer unit test is the gate. The bin edges are
  written in `analysis/frame/mod.rs:442` and `analysis/gpu/mod.rs:157`; `analyze_native_frame`
  (`frame/mod.rs:584`) bins uniformly. The default max-RGB run's direct peak is untouched
  (`pipeline/scenes.rs:157`); `--peak-source histogram99` and `histogram999` move (`scenes.rs:231`).

Evidence:

- `hdr_analyzer_mvp/src/analysis/histogram.rs`: `every_bin_reads_back_as_itself` (the round
  trip through `LumBins`), `readers_take_a_bin_at_the_pq_it_was_written_with` and
  `a_percentile_peak_never_exceeds_the_brightest_pixel`; `optimizer.rs`:
  `an_extreme_peak_targets_the_highlight_knee_in_nits` (a 1000-nit knee targets 970 to 1030 nits;
  the old reader gave about 305). The reader and optimizer tests fail with the old `b / 255`
  readers.
- Main's and the branch's analyzer on a 471-frame 4K HDR10 cut, default flags: the sidecars are
  identical apart from `version` and `analyzer_version`; the `.bin` differs in 471 bytes, all in
  the per-frame target block, whose median rose from 12 to 168 nits (5–22 before, 106–233 after).
- Gates: `scripts/cuda-parity.sh` PASS (written histograms unchanged on both backends), the L1
  regression gate without `--update`, `tool:l1_diff`, the test gate; CI on the PR.

Resolution: one `LumBins` serves the CPU writer, the CUDA bin LUT and the readers, which take a bin
at its centre's PQ; a percentile peak is capped at the frame's direct maximum; the dead uniform
binner `analyze_native_frame` is gone. Sidecar v8 (no field change) lets mkvdovi re-analyze a
pre-v8 sidecar whose peaks follow `histogram99`/`histogram999`; a pre-v6 one passes with an
advisory, and `--legacy-madvr-l1` warns for a `.bin` without a v8 sidecar. The owner ruled on
2026-11-27 that v8, like v7, does not restart the 1.0.0 clock.

### 2026-11-27: E7.4 Mux once at the source's rate; pipe the `--verify` extraction (PR #155)

Step text:

- [E7.4] Choose the timestamps file before the first mux when the raw stream's frame rate
  (mkvmerge `-J`; none means 25 fps) differs from the source's measured one; found on an RTX
  HDR encode (30 fps VUI in a 25 fps file, one wasted mux). `--verify` pipes ffmpeg into
  `dovi_tool extract-rpu -` instead of writing a full-size `verify_video.hevc`. Gate: unit
  tests, a muxed 30-in-25 clip, the verify tests; the verify time saved is measured.

Found on 2026-11-26 converting a 4K HDR10 episode encoded through NVIDIA RTX HDR (99,175 frames,
9.4 GB): its HEVC VUI states 30 fps inside a 25 fps MKV. mkvmerge muxed the raw stream at 30 fps,
the E7.3 check discarded the 9.4 GB output, and the retry with the timestamps file passed (2m40s
lost). `mkvmerge -J` on that raw stream reports 33,333,333 ns.

Evidence:

- `mkvdovi/src/pipeline/timing/tests.rs`: `deliver_muxes_a_stream_whose_vui_rate_differs_with_the_timestamps_file_first`
  (a 30 fps-VUI clip in a 25 fps container is muxed once, with the timestamps file; it fails
  with the prediction disabled), `first_timing_reads_the_rate_from_the_frames_not_ffprobes_estimate`
  and `first_timing_keeps_whole_millisecond_frames_of_a_matching_rate_on_the_stream_timing`
  (24000/1001 fps at lengths near 100k and 200k frames; a 0.5 ms margin flipped at 99,997).
- `mkvdovi/src/external.rs`: `piped_commands_*`, among them a 100 MB producer into a consumer
  that exits at once (it hung until the 30 s timeout before the fix).
- Verify extraction on the episode: the old path took 55.7 s (ffmpeg to `verify_video.hevc`)
  plus 113.0 s (`extract-rpu` from the file), 168.7 s; the pipe took 17.2 s on an idle disk and
  35.0 s beside the test gate, with a byte-identical `verify_rpu.bin`.
- Gate: fmt, clippy, `scripts/ci/test-gate.sh` (allowed skips only); CI on the PR.

Resolution: the first mux takes the timestamps file when the source's measured frames would drift
more than 3 ms from the stream's own timing; `--verify` writes no full-size video. E7.5 was folded
into this step on its branch. The cold review's one finding (a producer left unreaped on an early
setup error) was fixed in the PR without a reproducing test (NEEDS-HUMAN in the round record).

### 2026-11-25: E19 remote GPU measurement, study and reuse test (no step closed)

Question (owner): can the Modal GPU measurement that the owner's add-on runs for the NuvioTV fork
be built into hdr-analyze, so a host with a weak CPU measures in minutes? Answer: yes, with one
limit, the upload. The owner chose a script outside the binaries plus two safety flags (E19.1 to
E19.4) and ranked E19 in the engineering backlog.

Reuse test, run on 2026-11-25 with 0.8.0 on a 6 s synthetic 720p25 HLG clip (150 frames):
`mkvdovi manifest --work-dir` measured it on the Mac (CPU) and on the RTX 4070 host
(`--hwaccel cuda`, 150 NVDEC frames analyzed in place). Only `clip_measurements.bin` and its
`.l1.json` were copied beside a byte-identical copy of the clip in another directory. A plain
`mkvdovi clip.mkv --keep-source` there printed "Using existing measurements file" for both sets
and ran no analysis. The two `.bin` files are byte-identical, and the two converted files carry
the same RPU (equal SHA-256 of `dovi_tool extract-rpu`). Evidence:
`~/mkvdovi-work/e19-reuse-2026-11-25/` on the MacBook (`X` CPU measurement, `G` CUDA measurement,
`Y` and `Z` the two conversions with their logs).

What the code fixes:

- A sidecar is tied to its input by file name and byte size only
  (`mkvdovi/src/metadata/sidecar.rs`, the `source` check in the validation), and the analyzer
  records the file it opened (`hdr_analyzer_mvp/src/pipeline/mod.rs`, `SourceMetadata`). So the
  whole file is uploaded under its own name; a video-only remux would not validate.
- Measurements that do not validate lead to a local analysis with a warning, never a refusal
  (hence E19.2). `analyzer_version` is written but read only for the provenance line (E19.2).
- `--hwaccel cuda` falls back to CPU analysis or software decode with a message
  (`pipeline/analyze.rs`, `ffmpeg_io.rs`), so a paid GPU can measure on its CPU; the add-on's
  worker scrapes the log wording to catch it (hence E19.1). mkvdovi builds the analyzer command
  itself (`mkvdovi/src/pipeline/analyzer.rs`, `run_hdr_analyzer_at`) and passes no extra flag
  through, so E19.1 adds the flag on both sides.
- A CUDA build writes `analyzer_version` as `<version> (+cuda)` (`hdr_analyzer_mvp/src/cli.rs`,
  `VERSION`), so E19.2 compares the version without that suffix.
- The rule written when the Modal backend left (`docs/MKVDOVI_PIPELINE.md`, "mkvdovi never
  encodes video") bans remote encoding, not remote measurement.
- Modal Functions are Python only and there is no Rust SDK, so each user needs a Modal account,
  a token and the Python client. The Linux x64 release archive already carries the CUDA
  analyzer, so a Modal image can install it instead of compiling.

Numbers. Measured by the add-on's worker in November 2026 (prices of 2026-11-23), source fetched
from a URL at datacenter speed: an 8.06 GB, 58-minute 4K25 HLG episode downloaded in 103 s and
measured by `mkvdovi manifest` on a T4 in about 292 s; a 62,000-frame job costs about $0.07 (T4
$0.59/h).
The only CPU figure is 17 fps at 4K on an unrecorded machine (`docs/PERFORMANCE.md`), about 86
minutes for that episode. Not measured: any home upload rate, any weak-CPU rate, the T4 rate on
HDR10, and Modal's upload limits and resume behaviour.

Break-even. Remote measurement wins when the upload time plus the T4 time is below the local CPU
time. Upload time grows with bytes and CPU time with frames, so without the T4 time the rule is:
upload rate above the file's bitrate × (CPU fps ÷ video fps). The T4 time and the container
start raise that threshold by roughly a tenth. For the episode above (18.5 Mbit/s, 25 fps) at
17 fps the rule gives 12.6 Mbit/s, and about 13 Mbit/s with the measured T4 time: an assumed
50 Mbit/s line gives about 27 minutes against 86, a 10 Mbit/s line is slower than the CPU. An
assumed 60 GB, 2-hour UHD remux at 24 fps (67 Mbit/s) gives 47 Mbit/s by the rule and about 52
with an assumed T4 rate of 190 fps on HDR10, so a 50 Mbit/s line gains nothing. A file on a
datacenter host gains most.

Shapes not taken: a `mkvdovi` flag that shells out to the `modal` CLI (a Python and cloud
dependency in a shipped binary that CI cannot test, the removed backend's mechanism); a shared
web endpoint called from Rust (the owner's account would pay for and receive other people's
files).

### 2026-11-25: WS6.11 View the pulse files on the LG OLED C9 (PR #148)

Step: - [WS6.11][owner][reassess] View the pulse files on the LG OLED C9. Gate: pulse or steady per
  level, recorded in the log. Needs: WS6.10.

Viewed: the nine WS6.10 pulse files (forplex "WS6 Pulse", Season 01), built from hdr-analyze
c8a9b4f (`dovi_rpu_builder`) with dovi_tool 2.3.4; no mkvdovi run. Section 0: player Plex on the
Shield TV Pro, TV LG OLED C9, picture mode Dolby Vision Cinema ("on the same devices as always,
Dolby Vision activated (Cinema)"); Shield software, TV firmware, HDMI path and room light not
recorded. Dolby Vision active on every file.

The owner's words per file, as reported:
- E01 (L6, mastering peak and MaxCLL 4000 ↔ 1000 nits): "Steady, no change".
- E02 (L1 avg 1500 ↔ 2400 codes): "Top and bottom row switch to brighter every few seconds".
- E03 (L2 600-nit target, `trim_slope` 2048 ↔ 3072): "Steady, no change".
- E04 (L11 `content_type` 1 ↔ 2, `whitepoint` 0 ↔ 8): "Steady, no change".
- E05 (L1 min 0 ↔ 1000 codes): "Top row, from left the first 4 batches change brightness every
  few seconds".
- E06 (L2 100-nit target): "Steady, no change".
- E07 (L1 max 4000 ↔ 1000 nits): "Considerable boost on brightness on all rows, but the darker
  batches stays about the same".
- E08 (L2 1000-nit target): "Steady, no change".
- E09 (control): not reported.

Outcome, from the guide's pre-registered table: L1 max, avg and min pulse, so the chain applies
dynamic L1 frame by frame, the minimum included (the four patches are the 0.05, 0.5, 2 and 5-nit
greys); for P10.5 the measured L1 minimum can matter on the C9. None of the three L2 files pulses:
the C9 does not use the L2 trims on this path. L6 and L11 are steady: no per-scene response, which
does not show that the TV never reads them (it may read L6 once). The control was not reported;
the five steady files carry its scene refresh cadence, so a refresh flicker does not explain the
three L1 pulses.

Not covered: other devices, players and picture modes; which phase of each pulse is brighter; L2
fields other than `trim_slope`; which of the two L11 fields would act. Work directory:
`~/mkvdovi-work/ws6-pulse-2026-11-25/` (`RESULT.txt` holds the report verbatim, `episodes.txt` the
key).

Resolution: the C9 applies L1 (min included) per scene and ignores per-scene L2 trims, L6 and
L11; P10.5's gate is the owner's to state.

### 2026-11-25: WS6.10 Pulse files, one per level (PR #146)

Step: - [WS6.10][desk] Pulse files, one per level: a fixed pattern under RPUs that alternate one level
  (L1 min, max, avg; each L2 target; L6; L11) and a null-RPU control, from `dovi_rpu_builder`, as a
  Plex show. Gate: libplacebo pulses on L1 max and avg and is steady on the control.

Gate evidence, PR #146: one lossless 4K PQ pattern (12 greys from 0.05 to 1000 nits, four from 1500
to 4000 nits, six BT.2020 colours) is the base layer of nine 30 s files. Each pulse file alternates
one level every 2 s: L1 max 3696 ↔ 3079 codes, L1 avg 1500 ↔ 2400, L1 min 0 ↔ 1000; `trim_slope`
2048 ↔ 3072 of the 100-, 600- and 1000-nit L2 targets; L6 mastering peak and MaxCLL 4000 ↔ 1000
nits; L11 `content_type` 1 ↔ 2 with `whitepoint` 0 ↔ 8. Base L1 is 0 / 1500 / 3696. Renders with
ffmpeg n9.0.2's vf_libplacebo v7.374.0 (`peak_detect=0`, spline curve, SDR BT.2020 target) of the
middle frame of four phases: the 100-nit grey moves +4259 (16-bit) under the L1 max pulse and
−8152 under the L1 avg pulse; the control's four renders are byte-identical, and so are those of
L1 min, the three L2 files, L6 and L11 (libplacebo does not read them). Per file: the extracted RPU
equals the written one byte for byte, the base layer equals the pattern's (slice data and
parameter sets), all 750 decoded frames equal the pattern frame, every frame matches the plan and
differs from the control only in the pulsed level in phase B, and `dovi_tool info` shows only the
intended fields changed. The container record reads Profile 8.1, `dvhe.08.07`, BL+RPU. Evidence:
`~/mkvdovi-work/ws6-pulse-2026-11-25/` (`run.sh`, `gate.txt`, `build_checks.txt`, `versions.txt`;
the episode key stays there to keep the viewing blind). Delivered to forplex as "WS6 Pulse",
Season 01.

Decisions (agent, recommended; owner may override), moved from the item:
- The generator stays in the work directory, as WS6.8's did: each frame's RPU comes from
  `dovi_rpu_builder` and one level is then edited with `dolby_vision`; no builder API change, not
  an in-repo tool.
- The "null-RPU control" is the base RPU held constant, with scene refresh on the same frames as
  the pulse files, so a refresh flicker cannot read as a level response; not a file without an RPU.
- One knob per level: L2 pulses `trim_slope` per target, L6 the mastering peak and MaxCLL, L11
  `content_type` and `whitepoint` together (a pulse there will not tell which field acted); not
  every L2 field.

Checked 2026-11-25 @c8a9b4f: the 7.387.0 pin of `scripts/build-libplacebo.sh` is a curve-only build
(no Vulkan, no libdovi, `:29`), so renders run through ffmpeg's vf_libplacebo 7.374.0; renders need
`peak_detect=0`, a tone-mapping curve (not the clip recipe) and an L1 avg above 0.

Resolution: the pulse files are built and handed off; WS6.11 (the owner's C9 viewing) is next.

### 2026-11-19: E13.14 Split `acquire_measurements` by phase (PR #141)

Step: - [E13.14][corpus][batch] Split `acquire_measurements` (`mkvdovi/src/pipeline/measure.rs`, 221 lines) by
  phase; `fresh_analysis_args` (`:617`), shared with `mkvdovi manifest`, stays as it is.
  Needs: P12.1. Gate: the mkvdovi gate.

Gate evidence, PR #141: fmt, clippy and `scripts/ci/test-gate.sh` (816 passed, no test edited) and
green CI. The RPU-baseline part ran on the branch's release build with a `--features cuda`
analyzer, before and after the rebase onto E13.17: all 16 `rpu-baseline.sh compare
--require-identical-l1` runs against `~/mkvdovi-work/rpu-baseline/p12-1-f4ce701/` passed and every
`RPU.bin` was byte-identical. The own-log diff against `p12-1-f4ce701/` differs on 13 inputs in two
message texts that main changed after that capture (`sidecar v6` to `v7`, PR #136; the merged
P12.1 wording "(not stated by the container)"); against a capture from main@89f6432
(`main-89f6432/`) the own log lines are identical on all 16. Evidence: `e13-14-042a92f/` and
`e13-14-831b67f/` (rebased). Built by `/ship:roadmap-batch`; self-check four Opus lenses and
Fable 5.2 (no finding), Gemini 4 Neon high review LGTM, with one P2 note (`extract_hdr10plus`
takes `total_steps` by `&mut` and only reads it).

Resolution: `acquire_measurements` builds `Measured` and calls one private function per phase
(`extract_hdr10plus`, `measure_hdr10plus_hybrid`, `rebuild_mel`, `rebuild_profile8`,
`reuse_or_analyze`); the `#[expect]` marker is gone. `fresh_analysis_args` is unchanged, now at
`measure.rs:749`; the file has 786 lines. The two `--mdfix` rebuild bodies stay duplicated, a
candidate for a later simplification. No unit test reaches their success path; the two `mdfix/`
baseline inputs cover it.

### 2026-11-19: E13.17 Split `mdfix_notice` by phase (PR #142)

Step: - [E13.17][corpus][batch] Split `mdfix_notice` (`mkvdovi/src/pipeline/mdfix_notice.rs`, 160 lines) by
  phase. Needs: P12.1. Gate: the mkvdovi gate.

Gate evidence, PR #142: fmt, clippy and `scripts/ci/test-gate.sh` (816 passed, no test edited; the
13 `mdfix_notice` tests unchanged) and green CI. The RPU-baseline part ran as for E13.14: all 16
compares against `p12-1-f4ce701/` passed with byte-identical `RPU.bin`, and the own log lines equal
the capture from main@89f6432 on all 16 (two inputs under `--mdfix`). Evidence: `e13-17-49f6b07/`.
Built by `/ship:roadmap-batch`; self-check four Opus lenses (no finding), Gemini 4 Neon high
review LGTM.

Resolution: `mdfix_notice` builds the header and calls `push_l2_to_l8_lines`, `push_l9_lines` and
`push_l10_to_l255_lines` in the old level order; `unsampled_notice` gives the line for a source
RPU that could not be sampled. The `#[expect]` marker is gone. Open in E13: E13.6-E13.10, E13.12,
E13.13 and E13.18-E13.21.

### 2026-11-19: WS7.1 The display-mapping simulator with the per-frame histogram dump (PR #140)

Step: [WS7.1][gpu] The simulator, with the analyzer's per-frame histogram dump it needs (a
  `cuda-parity` path). Gate: the item gate.

Item gate: the simulator reproduces the numbers recomputed on 2026-10-03
([`CM_ANALYZE_PARITY.md`](CM_ANALYZE_PARITY.md)): for a 1000-nit shot on a 1000-nit panel, L1 max
+75 / +140 codes costs 14.6% / 24.4% at the peak with the spline, and nothing while L1 max stays
below the panel peak.

Owner decisions (2026-11-18): link libplacebo 7.387.0 (commit 275f7dea) instead of re-implementing
the curves; libplacebo's forms of st2094-10 and BT.2390; "reproduces" means within ±0.06 pp of the
printed numbers; the curve alone, with the render caveat in the limits; the pqhist dump registered
as a cross-binary contract (AGENTS.md, `.claude/workflow.md`, no CLAUDE.md line); a
`tool:display_sim` gate.

Gate evidence: `tools/display_sim` `gate_tests` (PR #140): spline −3.54 / −5.85 / −7.81 / −14.58 %
(+75 codes) and −6.50 / −10.40 / −13.65 / −24.38 % (+140) at 10 / 100 / 200 / 1000 nits; BT.2390
−2.46 % / −4.54 % at the peak and under 0.005 % below; a 600-nit panel with L1 max 100 codes low
+4.85 / +8.36 / +11.30 %; exactly 0 below the panel peak on all three curves. `scripts/cuda-parity.sh`
on the RTX 4070: CPU, CUDA and NVDEC dumps byte-identical at `--downscale 1`. The L1 regression
gate passed without `--update`. Local evidence: `~/mkvdovi-work/ws7-1-2026-11-18/evidence/`.

Findings for later steps: the 7.387.0 renderer maps every frame with an average whose L1 max
exceeds the display peak by more than a few codes into a dynamic target (1000-nit display, L1 avg
10 nits: 1027 nits, exposure 0.973) and runs peak detection by default; an L1 avg of 0 makes it fall
back to static HDR10 metadata. WS7.2 and WS6.10 renders need peak detection off.

Resolution: `hdr_analyzer_mvp --dump-pq-hist` writes per-frame 4096-bin PQ histograms (pqhist v1),
and `tools/display_sim` reports candidate against reference L1 as change in displayed light, clipped
share and steps on 100, 600 and 1000-nit displays. Open in WS7: WS7.2.

### 2026-11-18: E12.1 Build the CUDA release archives (PR #86)

Step: [E12.1][gpu] Build the Linux x64 and Windows x64 release archives with `--features cuda` as in
  the plan (embedded PTX, driver only), with the smoke tests, for v0.8.0. Gate: the item gate.

Item gate: the release archives report `+cuda` in `--version` and fall back cleanly to the CPU
without libcuda; the Windows archive runs GPU analysis with only the driver present;
`v0.8.0-rc.1` tested on the Windows side of the RTX 4070 dev host with the CUDA toolkits hidden
from `PATH`.

Gate evidence: PR #86 landed 2026-11-02 with the gate pending on the owner's Windows test. The
`release.yml` smoke tests check `(+cuda)` in each cuda archive's `--version` and run
`--hwaccel cuda` on the driverless runners, which must fall back to the CPU; they passed in the
rc.1 tag run 41643296848 (2026-11-03) and the v0.8.0 tag run 41817535981 (2026-11-04). The rc.1
Windows test passed on 2026-11-04: the Windows zip ran GPU analysis with only the driver and
matched the Linux `.bin` on one PQ and one HLG clip (log 2026-11-14, Release plan). v0.8.0 shipped
the cuda archives as Latest on 2026-11-04.

Resolution: the Linux x64 and Windows x64 release analyzers run GPU analysis with only the NVIDIA
driver (R560 or newer). Open in E12: E12.3.

### 2026-11-18: E12.2 Make NVDEC decode with CPU analysis match software decode (PR #136)

Step: [E12.2][gpu] Make NVDEC decode with CPU analysis match software decode: read P010 directly at
  downscale 1 in the analyzer, or have mkvdovi pass `--hwaccel none` to an analyzer without `+cuda`
  (NVDEC speed lost). Gate: with `--hwaccel cuda` and an analyzer without `cuda`, `.bin` and sidecar
  byte-identical to software decode on one PQ and one HLG cut, with a test for both sides.

Item context (moved from the roadmap):

- **Defect (found 2026-11-02, P1.1):** an analyzer without `+cuda` run with `--hwaccel cuda` (what
  mkvdovi passes on any NVIDIA host, `mkvdovi/src/pipeline/analyzer.rs` `run_hdr_analyzer`) decodes
  with NVDEC and sends the P010 frames through swscale even at downscale 1
  (`hdr_analyzer_mvp/src/pipeline/analyze.rs`, `needs_scaling`), so L1 and MaxCLL differ from
  software decode (MaxCLL 194 against 182 and 903 against 855 nits; log 2026-11-02). It also
  applies to a `+cuda` build whose CUDA analysis does not start.
- **Checked 2026-11-17 @05133ec:** a direct P010 read needs semi-planar chroma and `>> 6` (as in
  `crop.rs:195`) in every CPU reader: `analysis/frame/mod.rs:295`, `compute_hue_histogram`
  (`histogram.rs:255`), `reduced_set::Planes` (`frame/reduced_set.rs:60`), `apply_median3_denoise`
  (`frame/mod.rs:243`; `median3` forces CPU on NVDEC, `pipeline/analyze.rs:170`). The sidecar records
  `gpu`, not the decode route (`l1_sidecar.rs:117`), so reuse (`measure.rs:549`, manifest `reusable_pair`)
  cannot tell NVDEC sidecars apart. The mkvdovi-only fix leaves `+cuda` fallbacks affected.
- **Owner decisions 2026-11-17 (final):** the analyzer repacks NVDEC P010 frames at downscale 1
  instead of swscale; the L1 sidecar goes to v7 (no field changes). Under `--hwaccel cuda` mkvdovi
  re-analyzes, with a warning, a pre-v7 sidecar whose `analysis` block says `gpu: false` at
  downscale 1, in both reuse paths; a fresh v6 from an unfixed analyzer is refused after its run
  and the `.bin`, `.l1.json` and `.au.json` that run wrote are removed. A v1 sidecar (no `analysis`
  block) is not rejected and keeps its provenance warning. Plan and checks: `~/mkvdovi-work/e12-2/`.

Evidence: on one PQ (1443 frames) and one HLG (1550 frames) development cut, an analyzer built
without `cuda` wrote byte-identical `.bin` and `.l1.json` under `--hwaccel none` and `--hwaccel
cuda` (`cmp`), and the cuda run repacked every frame (`~/mkvdovi-work/e12-2/evidence/RESULT.md`).
`scripts/cuda-parity.sh` passes, with its new pass without `cuda` (test
`nvdec_cpu_analysis_matches_software_decode`, 7 cases including median3, st2094-10, crop detection
and a letterboxed `--crop-probes 0` clip). Hermetic tests in `pipeline/p010_tests.rs`; the red run
(final code without the repack branch) fails T1 at the samples. `scripts/ci/test-gate.sh` (804
passed), the L1 regression gate without `--update` and the `l1_diff` tests pass. No RPU baseline
sidecar is CPU at downscale 1, so none needs a refresh. Cold review: Gemini 4 Hydrogen high, LGTM.

Resolution: CPU analysis reads NVDEC frames unconverted; sidecar v7 marks the fix, and mkvdovi
re-analyzes older full-resolution CPU sidecars on NVIDIA hosts. Open in E12: E12.3.

### 2026-11-17: P12.1 Under `--mdfix`, fall back to the source RPU's L6 (PR #134)

Step: [P12.1][corpus] Under `--mdfix`, fall back to the sampled source RPU's L6 before the defaults.
  Changes delivered RPUs: own branch (`fix-p12-mdfix-source-l6`), RPU baselines updated; between
  E13 moves. Gate: the item gate, "every other RPU baseline byte-identical" checked with `sha256sum`
  of the `RPU.bin` files (`rpu-baseline.sh compare` ignores the CRC), plus `cargo mutants --in-diff`.

Item context (moved from the roadmap):

- Under `--mdfix` the mastering min/max come from the container or the defaults
  (`metadata::read_static_metadata` + `apply_static_defaults`, `mkvdovi/src/pipeline/config.rs:92-93`),
  never from the source RPU's L6. On r5 Inside Out 2 (P8.1, no ST 2086 in the container) the RPU's
  0.0001/1000 nits becomes 0.005/1000 nits and `source_min_pq` 7 becomes 62 on every frame
  (baseline `~/mkvdovi-work/rpu-baseline/0.6.0/mdfix/r5-inside-out-2-mind-console`). The only
  message is a generic "not found" warning.
- **Gate:** (owner, 2026-10-16) a unit test that is red on the parent; the r5 Inside Out 2
  `--mdfix` RPU carries the source L6 (0.0001/1000 nits, `source_min_pq` 7); every other RPU
  baseline byte-identical.

Gate evidence, PR #134 (`~/mkvdovi-work/rpu-baseline/p12-1-branch-0c09722/RESULT.md`, local):
`mkvdovi/tests/mdfix_source_l6.rs` builds a P8.1 clip without mastering metadata whose RPU L6
states 1000 / 0.0001 nits; it fails on the parent (L6 minimum 50, not 1) and passes on the branch
(L6 1000 / 1, `source_min_pq` 7, measured MaxCLL/MaxFALL). Release builds of the branch captured
the 19 P6.2 cases plus Joker under `--mdfix` at 0c09722: 19 `RPU.bin` sha256-identical to
main@a07c7c7, only r5 Inside Out 2 `--mdfix` differs (L6 minimum 50 -> 1, `source_min_pq` 62 -> 7
on all 1514 frames; L1, L6 peak and the measured 794/96 unchanged). r4, r5 and Joker under
`--mdfix` re-captured at 8bb4acd, identical. `cargo mutants --in-diff`: 30 caught, 0 missed (4
timeouts in an unbounded loop, replaced; its re-run 10 of 10 caught), then 7 caught, 3 unviable on
the review fixes. Unit tests: `pipeline::config::tests` (both sides of each rule; every raw minimum
0..=10000 survives `Level6::from_nits`).

Resolution: under `--mdfix` the source RPU's L6 fills the mastering peak and minimum the container
does not state, when plausible (peak 100..=10000, minimum 0..=1 nit); otherwise a warning names it.
MaxCLL/MaxFALL stay container, measured, default (Claude's reading of the gate; the owner can
change it). New baseline set `~/mkvdovi-work/rpu-baseline/p12-1-f4ce701/` for the E13 gates. Found
on the way: P12.2 (container-stated minimum truncated by `Level6::from_nits`).

### 2026-11-17: P6.2 Five source checks, warn-only (PR #133)

Step: [P6.2][corpus] Implement the five picked checks, warn-only: C5 source RPU L6 against the
  container, C1 measured MaxCLL above 1.25 × the stated MaxCLL, C4 HDR10+ or RPU L1 peak above
  1.25 × MaxCLL, C7 HDR10+ MaxScl 0 on every frame, C3 stated MaxFALL above MaxCLL. Gate: the
  item's step 2 gate (each check warns on a clip that has the problem and stays silent on one that
  does not; all RPU baselines byte-identical).

Gate evidence, PR #133: release builds of main@a07c7c7 and the branch converted 19 cases of the
development corpus (the E17.2 set of 16, a HotD MEL remux stating MaxCLL 100 / MaxFALL 400, an
Exodus HDR10 remux stating the same, Alien on the HDR10+ metadata path with `--peak-source
max-scl`, and Joker with `--mdfix`); `~/mkvdovi-work/rpu-baseline/p6-2-branch/RESULT.md`. Every
`RPU.bin` is byte-identical (`cmp`, CRC included) and `rpu-baseline.sh compare
--require-identical-l1` is clean. Warns: C5 on Joker (RPU 992/285, stated 676/87) and the HotD
remux; C4 (RPU form) on the HotD remux; C4 (HDR10+) on The Shining mountain road (MaxScl 3710,
histogram 2334, stated 1633); C1 on Deadloch beach (1292 / 973), The Shining mountain road
(4138 / 1633) and the Exodus remux; C3 on the Exodus remux; C7 on Alien with `max-scl`, whose
RPU then has L1 max 2081 on every frame. Silent on every other clip; C7 under the default
histogram peak source prints an info line (Alien ×2, Alita ×2). Under `--mdfix` Joker's new L6 is
the stated 0.0001/1000, 676/87. Unit tests: `pipeline/source_checks/tests.rs` (both sides of each
threshold) and `rpu_check::tests::the_sample_keeps_the_source_l6`.

Resolution: mkvdovi warns on the five contradictions and changes nothing. C5 compares the
mastering minimum exactly, per the C5 row below ("MDL any"); the 2026-10-17 survey list allowed
one 0.0001-nit unit. C7 runs after the hybrid, which takes the measured peak for a zero MaxScl.
Not covered in the repo: no test pins C7's place after the hybrid combine.

### 2026-11-16: E17.1 `--verify` checks for authored L8 and L10 blocks (PR #129)

Step: [E17.1][corpus][batch] Hard-fail `--verify` (`mkvdovi/src/verify.rs`) on duplicate L8
  `target_display_index` values, duplicate L10 target indices, an L8 target that resolves to
  neither a preset nor an L10 block of the same frame, and optional L8 fields whose presence
  disagrees with the block length. First check what the `dolby_vision` crate (3.4.0) already
  rejects at parse time, and drop the checks it covers. Gate: the item gate.

Gate evidence, PR #129: unit tests in `mkvdovi/src/verify/authored_blocks.rs` round-trip crafted
RPUs through the crate (`an_authored_rpu_and_a_generated_one_pass`, `a_duplicate_l8_target_fails`,
`a_duplicate_l10_target_fails`, `an_l8_target_needs_a_preset_or_an_l10_block_of_its_frame`), and
`verify_fails_on_an_l8_target_that_is_neither_a_preset_nor_an_l10_block` runs `--verify` on a
generated clip; no existing `--verify` test changed. The field-presence check was dropped: the
parser reads exactly the fields of the block length and the guard refuses a length without a
layout. The E13 mkvdovi gate: see the entry "E17.1 parked on a disputed finding" below (16 of 16
baseline compares identical, every real output consistent). CI green after one rerun of the
lint job, whose runner failed to install the toolchain. The owner answered "merge anyway" on
Gemini's DISPUTED P1 (2026-11-16, decision record on #129).

Resolution: `--verify` checks the authored L8 and L10 blocks on every frame; an RPU the crate
cannot parse skips the checks with a warning.

### E17: `--verify` checks for authored CM v4.0 blocks (moved from the roadmap)

- **Status:** Done, no step open: E17.1 merged as PR #129 (owner "merge anyway", F1 DISPUTED)
  and E17.2 as PR #121; [log](ROADMAP_LOG.md).
- **Gate:** each check has a unit test where a crafted RPU fails and a well-formed authored-style
  RPU passes; the existing `--verify` tests unchanged; the E13 mkvdovi gate passes.
- [E17.1][corpus][batch] Hard-fail `--verify` (`mkvdovi/src/verify.rs`) on duplicate L8
  `target_display_index` values, duplicate L10 target indices, an L8 target that resolves to
  neither a preset nor an L10 block of the same frame, and optional L8 fields whose presence
  disagrees with the block length. First check what the `dolby_vision` crate (3.4.0) already
  rejects at parse time, and drop the checks it covers. Gate: the item gate.
- **Decided 2026-11-15 (owner):** L8 targets 24 and 25 are presets (`trim_target_nits`); `--verify`
  parses the MEL passthrough RPU through `rpu_guard` and warns and skips these checks on a crate limit.
- **Decided 2026-11-16 (batch, recommended; owner may override):** the checks live in
  `mkvdovi/src/verify/authored_blocks.rs`, as `verify.rs` is near its 800-line limit; not taken: a
  split step. Any parse failure skips them with a warning, not only a guard refusal: the crate
  refuses L253 with a plain error (`cmv40.rs:56-64`); not taken: failing valid MEL outputs.

### 2026-11-16: owner answers after `/ship:roadmap-batch` (no step closed)

The owner took the recommended option on both questions the batch parked. E17.1: merge PR #129
anyway, with F1 DISPUTED. `CLAUDE.md`: its `--verify` line names the E17.1 checks; to stay within
24,000 bytes, the LSP position and cold-start detail moved to [`CI.md`](CI.md). Also from the run:
the batch's self-review changed `/ship:roadmap-batch` (the CI wait takes its SHA from
`git rev-parse`; a kept branch's old worktree is pruned first) and proposes that `CHANGELOG.md`
and Markdown docs not block a batch pairing; that one waits for the owner.

### 2026-11-16: E17.1 parked on a disputed finding (batch, no step closed)

`/ship:roadmap-batch` built E17.1 as PR #129 (`feat/e17-1-verify-authored-blocks` @d1c13d1). Its
gate passed: `scripts/ci/test-gate.sh` (759 passed), and the E13 mkvdovi gate on a release build
with a `+cuda` analyzer. There, all 16 `rpu-baseline.sh compare --require-identical-l1` runs
against `0.8.0/` passed, every `RPU.bin` was byte-identical, and all 16 real outputs printed "L8
and L10 blocks: consistent on all N frames"; evidence in `~/mkvdovi-work/rpu-baseline/e17-1-batch/`.
The rerun on the head rebased onto E7.1 (`e17-1-batch-rebased/`) gave the same result.
The pre-PR panel's three P3s: the docs gap and the untested call site were fixed
(`verify_fails_on_an_l8_target_that_is_neither_a_preset_nor_an_l10_block`); the narrowing of the
parse-failure skip to guard refusals was rejected, as the crate refuses L253 with a plain error.
Gemini 4 Hydrogen high raised one P1: a frame after frame 0 that does not parse would make
`parse_rpu_file` keep only the RPUs before it. It is DISPUTED: the crate returns an error when
fewer RPUs parse than start codes were found (`rpu/utils.rs:122-133`), and
`a_frame_after_the_first_that_does_not_parse_fails_the_whole_parse` passes on the reviewed code.
A DISPUTED finding leaves the merge to the owner (Waiting for the owner). The
`rpu_guard.rs:71` comment ("keeps the RPUs before the first one it cannot parse") is what the
finding read; it is worth rewording when the file is next touched.

### 2026-11-16: E7.1 Direct-MKV `dovi_tool` output frame count (PR #128)

Step: [E7.1][desk][batch] Direct-MKV `dovi_tool` steps (`mkvdovi/src/pipeline/dovi_steps.rs`,
  `pipeline/tests.rs`) still accept exit status plus non-empty output: compare the output's
  access units with the input's ffprobe packet count, and fall back to ffmpeg extraction on a
  mismatch or an unreadable count. Gate: the item's gate (1).

- **Decided 2026-11-15 (owner):** the expected count is the ffprobe packet count of the input
  (`timing::read_video_times`), not MediaInfo `FrameCount`; an unreadable count falls back.
- **Checked 2026-11-10 @efc8306:** the acceptance is `run_dovi_video_step`
  (`mkvdovi/src/pipeline/dovi_steps.rs:42`, `:66-71`), called by the clean-BL and MEL steps
  (`:173`, `:221`); its output is video, so it needs a video frame count, not the E7.2 RPU count.

Gate evidence, PR #128: `direct_mkv_step_with_a_truncated_output_falls_back_to_ffmpeg_extraction`
and `mel_conversion_with_a_truncated_direct_output_muxes_the_extracted_stream` fail on the parent
and pass; the other sides are `direct_mkv_step_with_the_source_frame_count_is_accepted_without_extraction`,
`direct_mkv_step_with_more_access_units_than_frames_falls_back_to_ffmpeg_extraction`,
`direct_mkv_step_whose_output_cannot_be_counted_falls_back_to_ffmpeg_extraction` and
`a_source_whose_frames_cannot_be_counted_skips_the_direct_mkv_read` (`mkvdovi/src/pipeline/tests.rs`).
The real-tool `profile7_mel_fast_path_counts_its_rpus` asserts that the direct read is kept.
`scripts/ci/test-gate.sh` (759 passed), CI green. Added time per file: one more read of the
source's packets (0.26 s for a 1200-frame 1080p file) and one count of the output stream (about
1 s per GB, warm cache). On real media, the E17.1 RPU-baseline rerun on a head that contains this
change (`~/mkvdovi-work/rpu-baseline/e17-1-batch-rebased/`) took the direct-MKV path on all 16
inputs (three Profile 7 MEL) with no fallback, and all 16 compares against `0.8.0/` passed.
Built by `/ship:roadmap-batch`; the pre-PR panel's three P3s were fixed;
Gemini 4 Hydrogen high review LGTM.

Resolution: a direct-MKV output is accepted only with the source's frame count; otherwise ffmpeg
extracts.

### 2026-11-16: P5.1 `hdr10plus_tool extract --skip-reorder` fallback (PR #126)

Step: [P5.1][desk][batch] `hdr10plus_tool extract --skip-reorder` fallback
  (`mkvdovi/src/pipeline/hdr10plus.rs`, `pipeline/measure.rs`, `pipeline/tests.rs`); an explicit
  hybrid refuses a `--skip-reorder` JSON. Gate: the item gate (step 1), plus both sides of the refusal.

- **Decided 2026-11-15 (owner):** an explicit `--hdr10plus-l1 hybrid` keeps refusing; the default
  and `hdr10plus` use the fallback JSON with its warning. (The HLG→PQ mastering-primaries item is
  gone: HLG now converts to Profile 8.4 without re-encoding.)

Gate evidence, PR #126: `a_failed_hdr10plus_extract_retries_with_skip_reorder_and_takes_its_json`
runs the real hdr10plus_tool behind a shim that fails the first call, and the fallback JSON's frame
count equals the video's; `a_working_hdr10plus_extract_runs_once_without_skip_reorder` is the other
side. The refusal, both sides: `an_explicit_hybrid_refuses_the_json_of_the_skip_reorder_fallback`,
`the_default_and_the_metadata_mode_take_the_json_of_the_skip_reorder_fallback`, and the resume
tests `a_reused_skip_reorder_json_refuses_an_explicit_hybrid_and_a_normal_one_does_not` and
`a_reused_skip_reorder_json_keeps_the_default_hybrid_and_the_metadata_mode` (all in
`mkvdovi/src/pipeline/tests.rs`). `scripts/ci/test-gate.sh` passed (only allowed skips), CI green.
Built by `/ship:roadmap-batch` (resumed from the 2026-11-15 run); the pre-PR panel's one P3 was
fixed (an I/O error in the HDR10+ extraction now prints its reason); Gemini 4 Hydrogen high review
LGTM.

Resolution: a failed normal extraction retries with `--skip-reorder`; a marker next to the JSON
keeps the warning and the explicit-hybrid refusal on resume.

### 2026-11-16: P9.6 Refuse an explicit hybrid when the unextracted scan fails (PR #125)

Step: [P9.6][desk][batch] Refuse an explicit hybrid when `hdr10plus_tool` extracts nothing and the
  coverage scan fails (`judge_unextracted`, `mkvdovi/src/pipeline/hdr10plus_coverage.rs`); the
  default and `hdr10plus` keep the warning (owner, 2026-11-15). Gate: unit tests on both sides.

Gate evidence, PR #125: `a_scan_that_fails_after_no_extraction_refuses_an_explicit_hybrid` (an
oversized SEI and a malformed stream; fails on the parent commit) and
`unextracted_payloads_warn_or_refuse_an_explicit_hybrid` in
`mkvdovi/src/pipeline/hdr10plus_coverage/tests.rs`, both sides; `scripts/ci/test-gate.sh` passed
(only allowed skips), CI green. Built by `/ship:roadmap-batch`; the pre-PR panel found nothing;
Gemini 4 Hydrogen high review LGTM, its two P2 doc notes fixed in this docs PR
(`docs/FORMAT_COMPATIBILITY.md`, the `hdr10plus_coverage.rs` module doc).

Resolution: every failed coverage scan refuses an explicit hybrid, with or without extracted
metadata; `coverage.own == 0` and a missing extracted stream still fall back.

### 2026-11-15: `CLAUDE.md` names the E17.2 record check (no step closed)

The owner approved the `--verify` wording proposed in the E17.2 entry below; it is now in
`CLAUDE.md` "mkvdovi operational gotchas". To stay under the 24,000-byte budget, two details left
`CLAUDE.md`: why the CUDA clippy needs no GPU (cudarc loads the driver at runtime, now in
[`CI.md`](CI.md)), and the code-search note "2026-10-24 audit: 0 LSP calls in 219 sessions".

### 2026-11-15: owner answers after `/ship:roadmap-batch` (no step closed)

The owner took the recommended option on the four questions the batch parked. E7.1: the expected
count is the input's ffprobe packet count, and an unreadable count falls back to ffmpeg extraction.
P5.1: an explicit hybrid keeps refusing a `--skip-reorder` JSON. E17.1: L8 targets 24 and 25 are
presets, and `--verify` parses the MEL passthrough RPU through `rpu_guard`, warning and skipping
on a crate limit. P9: a failed scan on the unextracted path refuses an explicit hybrid too, new
step P9.6. The Decided bullets are in `ROADMAP.md`; the `CLAUDE.md:89` wording stays on the list.

### 2026-11-15: E17.2 Check the whole DV config record of every output (PR #121)

Step: [E17.2][desk][batch] Check the whole DV config record of every output (`mkvdovi/src/verify.rs`):
  profile 8, a level, RPU and BL present, no EL, compatibility ID 1 (PQ) or 4 (HLG); today only
  the HLG ID is read. Gate: unit tests on canned ffprobe output, both sides; the existing
  `--verify` tests unchanged.

- **Decided 2026-11-15 (batch, recommended; owner may override):** the one existing assertion
  that pinned the HLG-only check (`pq_verify_passes_when_the_sidecar_is_missing`,
  `!log.contains("compatibility ID")`) now asserts the PQ ID 1 line; not taken: PQ wording that
  avoids the phrase.

Gate evidence, PR #121: unit tests in `mkvdovi/src/verify/dv_record.rs` on canned ffprobe 9.0.2
output, both sides of every field; `scripts/ci/test-gate.sh` (739 passed) and green CI. The mkvdovi
gate on the branch's release build with a `--features cuda` analyzer: all 16 RPU-baseline compares
against `0.8.0/` identical, every `RPU.bin` byte-identical, and the record check passed on all 16
real outputs (PQ ID 1, HLG ID 4); evidence in `~/mkvdovi-work/rpu-baseline/e17-2-batch/`. Built by
`/ship:roadmap-batch`; the pre-PR panel's two P3s were fixed (an ffprobe that reads no record now
warns, as an old one cannot read it from Matroska; a PQ ID mismatch names the missing VUI transfer
tag); Gemini 4 Hydrogen high review LGTM.

Resolution: `--verify` checks the whole record. Stale and not editable by a batch: `CLAUDE.md:89`.
Proposed wording: "- **`--verify`** hard-fails malformed metadata, a Dolby Vision configuration
record that is not Profile 8 with RPU and base layer, no enhancement layer and compatibility ID 1
(PQ) or 4 (HLG), frame-count mismatches, a wrong CM version, an HLG composer mismatch, and
(generated RPUs) a source range or L1 that differs from the sidecar after the clamp."

### 2026-11-15: E17.1 stopped before code (batch, no step closed)

The `/ship:roadmap-batch` builder of E17.1 stopped on two rules that neither `dolby_vision` 3.4.0
nor the repo docs settle; both are under "Waiting for the owner". Its research, kept for the next
build: duplicate L8 and L10 target indices are not rejected by the crate (`cmv40.rs:121-170` only
counts blocks; `extension_metadata/mod.rs:57-71` adds without a duplicate check), so both checks
stay. The L8 field-presence check can go: the parser reads fields by length (`level8.rs:69-93`)
and requires zero padding (`blocks/mod.rs:195-223`), but a length outside 10/12/13/19/25 reaches
`unreachable!` (`level8.rs:174-181`), so `--verify` must parse through `rpu_guard`
(`mkvdovi/src/rpu_guard.rs:184-185`). Authored L8 and L10 reach an output only on the MEL fast
path, which calls `verify_post_mux` with no delivery (`pipeline/dovi_steps.rs:406`), so today's
`--verify` reads only frame 0 there. Moved from P6 to keep `ROADMAP.md` under budget:

- **Checked 2026-10-11 (fix-l6-zero-light-levels):** none of the seven saved rpu-baseline inputs
  has a container 0, so the baselines do not cover the container-0 fix; unit and clip tests do,
  including the L6 of a generated `extra.json`.

### 2026-11-15: E13.16 Split mkvdovi's `main` by phase (PR #118)

Step: - [E13.16][corpus][batch] Split mkvdovi's `main` (`mkvdovi/src/main.rs`, 188 lines) by phase. Gate: the
  mkvdovi gate.

Gate evidence, PR #118: fmt, clippy and `scripts/ci/test-gate.sh` (727 passed, no test edited) and
green CI. The RPU-baseline part ran on the branch's release build with a `--features cuda`
analyzer, as the 0.8.0 captures: all 16 `rpu-baseline.sh compare --require-identical-l1` runs
against `~/mkvdovi-work/rpu-baseline/0.8.0/` passed and every `RPU.bin` was byte-identical; the
own-log diff only adds the E7.2, E7.3 and P9.4 check lines main gained after 0.8.0 (none removed).
A first run with a CPU-only analyzer (NVDEC decode, CPU analysis: the E12.2 path) changed L1 on
10 of 16 cuts and outside L1 nothing; it does not count. Evidence: `e13-16-batch/` (that run in
`nocuda-run/`). Built by `/ship:roadmap-batch`; self-check four Opus lenses (no finding), Gemini 4
Hydrogen high review LGTM.

Resolution: `main` calls seven private phase functions in the old order; the `#[expect]` marker is
gone. Moved here from the item to keep `ROADMAP.md` under budget:

- **Checked 2026-11-05 @cd44e61:** `e13-step5/` holds only the step 5 analyzer `.bin` captures, no
  `rpu-baseline.sh` stems, so the mkvdovi gate now names the `0.8.0/` sets (`0.8.0/run-prerelease.sh`,
  16 compares identical). Both analyzer gates pass `--disable-optimizer`, so E13.6 diffs
  optimizer-enabled `.bin` files. No open branch touches `mkvdovi/src/pipeline/`; `feat/dev-corpus`
  is 11 commits ahead of main and cannot land (owner list).

P5.1 was built in the same batch and held: on main an explicit hybrid refuses a file whose
extract fails while it has payloads, and the `--skip-reorder` JSON would let it convert. The
resume finding of its pre-PR panel is fixed on the branch; the policy waits for the owner.

### 2026-11-15: P9.5 Refuse an explicit hybrid when the HDR10+ count fails (PR #116)

Step: - [P9.5][desk][batch] Refuse an explicit `--hdr10plus-l1 hybrid` when the HDR10+ coverage scan fails
  (an SEI over the 256 KiB cap, a malformed stream), instead of only warning
  (`judge_extracted`, `mkvdovi/src/pipeline/hdr10plus_coverage.rs:410`); the default keeps the
  warning (Codex P1 on PR #109, owner 2026-11-12). Gate: a failed scan refuses an explicit hybrid
  before analysis and only warns under the default and `hdr10plus`, in unit and clip tests.

Gate evidence, PR #116: the unit test `a_scan_that_fails_refuses_an_explicit_hybrid_and_warns_otherwise`
(an oversized SEI and a malformed stream, both flags) and the clip test
`a_failed_count_warns_under_the_default_and_the_metadata_mode_and_refuses_an_explicit_hybrid`
(`mkvdovi/tests/hdr10plus_coverage.rs`) fail on the parent and pass; `scripts/ci/test-gate.sh`
passed (727 tests, only allowed skips) and CI was green. Built by `/ship:roadmap-batch` in routed
mode; the pre-PR panel (four Opus lenses) ran as self-check, and Gemini 4 Hydrogen high reviewed
it cold (LGTM; Codex is disabled). See the PR's review record.

Resolution: `judge_extracted` refuses a failed scan under an explicit hybrid. The panel found that
`judge_unextracted` still keeps a failed scan as `NoPayloads` when `hdr10plus_tool` extracts
nothing (pinned by `unextracted_payloads_warn_or_refuse_an_explicit_hybrid`); that path is outside
the step and waits under "Waiting for the owner". E7.1 stopped in the same batch before any code:
the source of the expected frame count is an owner question too.

### 2026-11-15: roadmap shaped for `/ship:roadmap-batch` (no step closed)

Eight steps got the `[batch]` tag (owner, 2026-11-15): P9.5, E7.1, P5.1, E17.1, E17.2, E13.14,
E13.16 and E13.17; E7.1, P5.1, E17.1 and E17.2 now name the file they change. The contract moved
to 1.2 with `## Unattended` `none` and no `self-review`, so a batch runs in routed mode. The
pre-PR self-check added `pipeline/tests.rs` to E7.1 and P5.1 (both put fake-tool tests there),
`Needs: P12.1` to E13.14 and E13.17 (P12.1 edits both functions), and moved the mkvdovi gate into
E13's Gate bullet, which batch hands to its builder; E17's gate now points at it. To keep
`ROADMAP.md` under its byte budget, the Checked bullet of the finished item E15 moved here
verbatim:

- **Checked 2026-11-05 @7ec5c49:** callers use `parse_source_rpu_file` (`mkvdovi/src/rpu_check.rs:335`,
  `:450`, `:467`). In `dolby_vision` 3.4.0 the reserved-block allocation is unreachable (`ensure!(false)`
  first, `cmv29.rs:57`, `cmv40.rs:57`); the count is `extension_metadata/mod.rs:114`. The crate reads
  the DM payload also under `use_prev_vdr_rpu_flag` (`dovi_rpu.rs:186`); the walk
  follows it there too. P15.4's import must use the same guarded parse.

### 2026-11-14: P16.3 Versioning of the library crates (PR #113)

Step: - [P16.3][owner] Versioning of the library crates. Gate: the policy is in `docs/RELEASING.md`
  "Library crates". (On `main` before this PR: "Versioning of the library crates: locked to the
  binaries, or their own semver and crates.io. Gate: TODO(owner).")

Gate evidence, PR #113: the owner's decision of 2026-11-14 is in
[`RELEASING.md`](RELEASING.md) "Library crates": their own version line from 0.1.0, `lib-vX.Y.Z`
git tags instead of crates.io, MINOR for API breaks (also a new variant or field of an exhaustive
type) and for changed RPU bytes, formats versioned on the line whose crate defines them, and a C
ABI that starts unstable. The pre-PR panel's five doc findings were fixed in the PR; Codex (exec
and GitHub) said LGTM. See the PR's review record.

Resolution: the policy is recorded and takes effect with the split, P16.7; P16.8 (crates.io)
waits for P16.2 and P16.7. P16.1 now needs P16.7.

### 2026-11-14: roadmap review (library direction, FEL reopened, research check)

No step closed. The roadmap was reviewed against the NuvioTV fork's roadmap (its
`perf/shield-pass` branch), AetherEngine at `578bec3d` and a short search for newer sources. The
decisions are in `ROADMAP.md` (Priorities entry 12, P16, R3, the FEL item).

**Owner decisions (2026-11-14).**
- hdr-analyze becomes the library that players link: a Rust API and a C ABI built with cargo-c.
  Player code stays in the fork, and no playback engine is built here. New item P16; plan in
  [`RPU_BUILDER.md`](RPU_BUILDER.md) "Library plan".
- P16 and R3 sit in a new last priority entry until the owner places them.

**FEL (owner, 2026-11-12, recorded with this review).** The hold of 2026-10-13 (confirmed
2026-10-17: "revisit after 1.0.0") is lifted for offline work: a reference reconstruction and
RPU-only experiments on a local branch, with no re-encoded test file. FEL code enters `mkvdovi`
only after v0.9.0 and after E7.1, E13.12, E13.13, E13.14 and E13.16. The item's earlier gate line
("when the owner lifts the hold, the F0 gate of the local `FEL_ROADMAP.md` applies", owner,
2026-10-17) left the item, because the local plan was rewritten on 2026-11-12. Moved from the
item and still true: E15.1 keeps a malformed source RPU (Profile 7, or one found by the RPU sniff)
from aborting `mkvdovi` before the FEL refusal; AetherEngine's residual on/off measure and
POC-slot pairing fit FEL_PLAN §5d and §6, and its float composer is no reference (2026-11-05).

**Findings.**
- The fork's roadmap names eight steps "in hdr-analyze" (DV1.5, DV2.5, DV2.6, DV4.2, DV4.10,
  DV4.12, DV7.6, DV7.8). None had an item here; the table is in `RPU_BUILDER.md` "Library plan".
- The fork's `native/rpu_builder` pins `eb727a0`, 17 commits behind `main`; two of them touch the
  builder crates (#96, #99).
- AetherEngine 7.61.0 (2026-11-08) ships a "FEL curve fold" that matches candidates (b) and (c) of
  `FEL_PLAN.md`, public here since 2026-10-03 (`6c5bf8d`); `FEL_PLAN.md` has cited AetherEngine's
  composer since 2026-10-21 (`5b5a4f0`). Its repository does not name hdr-analyze; whether the
  fold is derived or independent cannot be told. Method and limits: `FEL_PLAN.md` section 9.

**Notes, no step** (one short search; "not found" is not "does not exist").
- SMPTE ST 2094-50 (Application #5, "Eclipsa Video"; Google with Apple and NBCUniversal;
  finalised 2026-08 according to Phoronix): a reference white and headroom-adaptive gain curves.
  Sources: <https://github.com/SMPTE/st2094-50> (public committee drafts), MediaInfoLib PR #2831
  and issue #2654 (ITU-T T.35 with country code 0xB5, provider code 0x0090, oriented code 0x0001,
  in AVC and HEVC SEI, AV1 metadata OBUs and Matroska block additions), Vulkan 1.4.366
  `VK_GOOGLE_hdr_SMPTE_ST_2094_50_metadata`. The standard itself was not read: that is R3.1.
- Shot detection: PERSIST (arXiv 2608.29287, 2026-08-29, code at
  <https://github.com/linty5/PERSIST>, licence not checked) fires a cut only when the change
  persists. Its abstract reports about half of TransNetV2's flash, overlay and archive false
  positives at matched recall. It is a candidate scoring reference for E4.3, not analyzer code.
- libplacebo v7.387.0 (2026-10-25) releases Profile 7 FEL merging, corrects Dolby Vision
  reshaping to ETSI GS CCM 001, changes the units of the reshaping pivots, respects signalled
  black level for PQ and changes tone mapping. Before WS7.1 and WS6.10, re-check on a pinned
  version: the "reads only L1 max/avg, the source range and the reshaping" limit and the WS7 gate
  numbers.
- Dolby Vision 2 and HDR10+ Advanced are live on televisions since 2026-08-04 and 2026-08-06
  (Samsung's 2026 range with Prime Video; Hisense's 2026 UX, UR9, UR8 and U7). No public bitstream
  or metadata specification was found; the non-goal is reworded, not dropped.
- `dolby_vision` on crates.io is still 3.4.0 (2026-08-12). `libdovi` is built with cargo-c
  (`cargo cinstall`), the model for P16.
- Unverified: a catalogue page lists ITU-R BT.2408-9 (03/2026); the docs cite BT.2408-8.
- Not found: newer public work on grain-robust max-RGB or learned L1 prediction, or a quality
  metric for dynamic tone mapping beyond ColorVideoVDP-tm (noted below).

**Moved from `ROADMAP.md`** to keep it under its byte budget (history, no rule):
- Owner directions, carried out: (2026-11-04) P15 goes ahead of the then Next up, its steps in
  their own order (P15.1, P15.2, then P15.3, P15.4); E15.1 ranks with P15 as P15.4's prerequisite
  (2026-11-05), and its review added E15.2. (2026-11-07) E7.3, then E7.2, go ahead of P9.4: E7.3
  delivers wrong video timing, and the source is then deleted. (2026-11-09) WS0.2 goes ahead of
  P9.4: one scorecard of the delivered RPU against retail before WS1.5, WS7 and P10 change L1.
- Waiting for the owner, intro: the decisions of 2026-10-17 settled the P9 scoring rule, P13 L2,
  E14.2, the P8 second device, E12 NVRTC, the P10 evidence and the gates of every `TODO(owner)`
  step then listed.
- Release plan: `v0.8.0-rc.1` was published 2026-11-03 and passed the Windows test on 2026-11-04:
  the Windows zip ran GPU analysis with only the driver and matched the Linux `.bin` on one PQ and
  one HLG clip. The 1.0.0 row read: the WS6 `code / 1023` question answered by the discriminating
  canary or the neutral-finder probe (WS6.3–WS6.9, WS6 gate (3)); a second device is not required
  because none is available.
- Priority 1: `--hlg-composer bt2100` and the input refusal landed 2026-10-03; other devices than
  the C9 stay untested.
- Priorities 2 and 4, items E8 and E9: the prerequisite E13.5 (analyzer split, before the sidecar
  v6 step P9.2 and before E8.1 and E9.1, because E8.1 moves the default `.bin`) was met on
  2026-10-17 (#59). Priority 4: the three L6 defects found 2026-10-07 were fixed 2026-10-11; the
  CPU default was decided in P1.1 (2026-11-02).
- E13 sequencing: the refactor was no priority of its own; its steps were prerequisites of
  priorities 2 and 4.
- Metered tests: the by-eye reading of WS6.9 on 2026-10-29 did not meet its gate, and the
  `code / 1023` question no longer depends on it (WS6.6 answered it).
- WS6 status: WS6.3, WS6.4 (PR #66), WS6.8 (PR #78), WS6.5 and WS6.6 (PR #80) closed; WS6.9 is
  metered with the i1Display Pro in Dolby Vision Cinema (owner decision), files in
  `~/mkvdovi-work/ws6-neutral-probe-2026-10-27/`.
- WS1: the per-shot bias of `max` against retail L1 is +148 to +162 codes on Alita: Battle Angel
  (digital, largely computer-generated) and +88 and +162 on Skyfall (both Profile 7 MEL); one lead
  is the reference's spatial or temporal treatment of small highlights. With the 2×2 reduced set,
  shots below retail rise from 5 to 9.
- P14 status: the prototype writes a luma polynomial plus chroma MMR; the HDR10 fallback is
  untouched; the dim series is CM v4.0, and well-exposed titles looked unchanged.
- Non-goal, earlier wording: "Neither has public technical content: the announcements name
  features, and no bitstream or metadata specification is published."
- Moved later the same day, with the library versioning decision: priority 5, the `--mdfix`
  notice that names the dropped levels shipped 2026-10-15, and P13 closed 2026-10-17 (v29 stays
  without L2); priority 7, real material per format landed 2026-10-05.

### 2026-11-11: P9.4 Count the frames that carry their own HDR10+ payload (PR #109)

Step: - [P9.4][corpus] Count the frames that carry their own HDR10+ payload; `hdr10plus_tool` fills a
  gap with the previous frame's, so partial coverage is silent today. Warn below full coverage;
  refuse under an explicit `--hdr10plus-l1 hybrid`. Gate: corpus coverage counts in the log first;
  then the warning fires on a gap clip and stays silent on a full one.

Gate evidence, PR #109:
- Corpus counts first: the entry below (all 14 HDR10+ development cuts fully covered; the built
  mkvdovi count matches the reference scanner on all 14).
- Warning on a gap clip, silence on a full one: `mkvdovi/tests/hdr10plus_coverage.rs`
  `full_coverage_converts_with_the_count_and_no_warning`,
  `a_coverage_gap_warns_under_the_default_and_the_metadata_mode_and_refuses_an_explicit_hybrid` and
  `a_coverage_gap_at_the_start_is_named_instead_of_no_dynamic_metadata` (a start gap makes
  `hdr10plus_tool` extract nothing; the default warns with the counts and falls back to HDR10
  analysis, an explicit hybrid refuses). They ran in `scripts/ci/test-gate.sh` (725 tests, only
  allowed skips) and in CI on PR #109.
- Review: one Codex P1 left for the owner (a failed coverage scan only warns, also under an
  explicit hybrid; the warn-only rule is pinned by
  `only_a_trusted_partial_count_under_an_explicit_hybrid_refuses`). See the PR's review record.

Checked 2026-11-10 @efc8306 (moved from the P9 item): `hybrid::apply` compares the gap-filled
`SceneInfo` length (`mkvdovi/src/pipeline/hybrid.rs:229`); count the payloads before the fill
(`tools/rpu_builder_check/src/payloads.rs:80`), also on a resumed JSON (`pipeline/hdr10plus.rs:158`).
A parser dependency changes `Cargo.lock` (gates `clippy-cuda`, `cuda-parity`, `l1-regression`).
The default only warns: no `Hdr10PlusMode::after_failure` (`pipeline/measure.rs:49`).

Resolution: mkvdovi counts the frames with their own HDR10+ payload on every HDR10+ conversion;
partial coverage warns, and an explicit hybrid refuses it before analysis.

### 2026-11-11: P9.4 HDR10+ payload coverage of the development corpus (gate part 1, no PR yet)

The P9.4 gate asks for corpus counts before any warning is built. Fourteen of the 45 development
cuts are HDR10+ (manifest `hdr_format` names ST 2094 App 4); the other 31 carry no HDR10+ payload.
On all 14, every frame carries its own payload: coverage 100 %, longest gap 0, and no cut has
payloads only on scene-start or IRAP pictures. The frame count of each cut equals `ffprobe
-count_packets` and the length of `hdr10plus_tool`'s `SceneInfo`.

| Title (scene) | Frames | Own payload | Distinct payloads |
|---|---|---|---|
| Saving Private Ryan (Omaha beach) | 1449 | 1449 | 13 |
| Saving Private Ryan (church at night) | 1453 | 1453 | 2 |
| Saving Private Ryan (Ramelle) | 1450 | 1450 | 23 |
| Patriot S01E06 | 2825 | 2825 | 11 |
| Top Gun: Maverick (Darkstar) | 1453 | 1453 | 39 |
| Deadloch (beach day) | 1552 | 1552 | 14 |
| Deadloch (shoreline night) | 1552 | 1552 | 22 |
| Alita: Battle Angel (airlock night) | 1462 | 1462 | 13 |
| Alita: Battle Angel (Iron City day) | 1458 | 1458 | 16 |
| The Shining (hedge maze night) | 1469 | 1469 | 1 |
| The Shining (mountain road day) | 1461 | 1461 | 3 |
| Alien (derelict chamber) | 1442 | 1442 | 19 |
| Alien (Nostromo corridor) | 1445 | 1445 | 1 |
| The Revenant (snow traverse) | 1448 | 1448 | 2 |

Method: a Python reference scanner over the Annex B stream (the first T.35 message of each prefix
SEI with the identity B5 003C 0001 04 01, as `tools/rpu_builder_check/src/payloads.rs` picks it),
one access unit per picture. A control with the payload stripped from 1148 of 1552 frames reads
404 frames (26 %), while `hdr10plus_tool` still writes all 1552 `SceneInfo` entries, so its JSON
cannot show coverage. Limit: 8 titles in cuts of about a minute; gaps elsewhere in the films are
not measured. The corpus shows no scene-start-only pattern, so the step's "warn below full
coverage" stands. FFmpeg cannot count it either: its HEVC decoder carries the last payload forward
to every later frame (`libavcodec/hevc/hevcdec.c` `set_side_data`, n9.0.2), so `ffprobe
-show_frames` sees only a gap at the start of the stream, and a start gap, two payload NALs in one
picture or a payload after the first slice make `hdr10plus_tool extract` fail. Evidence and
scripts: `~/mkvdovi-work/p9-4-coverage-2026-11-11/`.

Re-count with the built mkvdovi (a652959, `--hdr10plus-l1 hdr10plus`, dev tier only,
`recount.sh`): mkvdovi takes the HDR10+ path on 5 of the 14 cuts (Patriot, both Deadloch, both
Alien) and prints "HDR10+ payloads: all N frames carry their own" with the counts above; the scan
took under a second per cut. The other 9 are Dolby Vision sources (Profile 7 FEL, Profile 7 MEL,
Profile 8) whose HDR10+ SEI mkvdovi does not read, because the Dolby Vision route comes first.
With their RPU and enhancement-layer NAL units removed in scratch (`recount-dv.sh`, FFmpeg
`filter_units=remove_types=62|63`, then mkvmerge), mkvdovi detects all 9 as HDR10+ and counts
every frame, again matching the table: the built scan agrees with the reference on all 14 cuts.

### 2026-11-09: WS8.1 Grain on the synthetic highlights and odd offsets (PR #106)

Step: - [WS8.1][desk] Grain on the synthetic highlights and odd offsets (today they carry no grain and
  fill exactly one chroma quad). Gate: the item gate (synthetic material comes from a committed,
  reproducible generator; truth files are present; the L1 gate or the development corpus uses the
  material).

Gate evidence, PR #106 (local detail in `~/mkvdovi-work/ws8-1-highlight-2026-11-09/RESULT.md`):
- Committed generator: `scripts/corpus/make_highlight_pair.py`, pure Python with integer sample
  arithmetic. Two runs gave the same raw sha256 for both twins. The grainy highlight is
  820 + (grainy - clean) less its local mean (the owner chose this real-grain transplant over
  seeded grain, 2026-11-09). Segments: 2x2 at all four grid phases, 8x8 on and off the grid,
  32x32, one- and three-frame flashes, a 2x2 moving one pixel per frame.
- Test: `hdr_analyzer_mvp/tests/highlight_pair.rs` checks grain, the four phases, the truth against
  block occupancy computed from the geometry, and the analyzer's pixel and `st2094-10` peaks
  against the truth. Its refusal tests cover short inputs, negative offsets, an output that names
  an input, and stale truth after a failed rerun.
- Truth files: `truth/highlight.json` of both D5 highlight cuts; their manifests carry
  `.highlight.truth`. The decoded x265 output of both twins matches the generator's raw sha256.
- Corpus uses it: both D5 entries rerun and accepted as baselines. Expect column: clean +0.0, grain
  -88.8 (the default `max` reads a grainy 2x2 up to 89 codes below the highlight code). Analyzer
  vs truth: 0.00 codes worst case on every highlight frame, both twins, `max` and `st2094-10`.
- Not changed: the in-test fixture `hdr_analyzer_mvp/tests/synthetic_accuracy.rs:455` keeps its
  grainless one-quad highlight; WS0.1 brings the WS8 synthetic cases into the CI L1 gate.
- The highlight chroma stays neutral in the grainy twin too, so a highlight pixel's R'G'B' is its
  luma and the truth is exact; only luma grain is transplanted.

Checked 2026-11-09 @01aec43 (moved from the WS8 item): the D5 pair's generator lived only in
`~/mkvdovi-work/corpus/src/` and painted Y 820 at even sizes and offsets, so no highlight left a
2x2 block. The reduced-set grid is anchored at the crop's top-left
(`hdr_analyzer_mvp/src/analysis/frame/reduced_set.rs:3`); the generator's truth names its grid
anchor (`grid_anchor`, the picture's top-left, the analyzer's grid under `--no-crop`).

Resolution: the WS8 material now has a committed, reproducible generator for grainy, off-grid
highlights, and the development corpus scores it.

### 2026-11-09: WS1.5 Opt-in ST 2094-10 reduced-set estimator (PR #105)

Step: - [WS1.5][gpu][corpus] Opt-in ST 2094-10 reduced-set estimator, PQ path (HLG later): 2×2 blocks
  from the crop's top-left, partial at an odd edge, components averaged in linear light (one PQ
  EOTF table, same f32 arithmetic on CPU and CUDA), min per §6.1.3 as a diagnostic; sidecar
  `peak_estimator` value, `tools/l1_diff`. Gate: a test reproduces the 2026-11-07 per-shot numbers
  of the four Alita and Skyfall cuts within 1 code; an odd-anchor case; CPU = CUDA; default `.bin`
  unchanged (L1 gate without `--update`).

Gate evidence, PR #105:
- Per-shot reproduction: `reproduce.py` in `~/mkvdovi-work/ws1-5-reduced-set-2026-11-09/` (run by
  `run.sh`; `RESULT.md`, `RESULT.json`). It fails when any per-shot value is more than 1 code from
  the 2026-11-07 spike (variant B, linear light). It ran on a clean tree at the PR's analyzer
  commit, with `--peak-estimator st2094-10 --peak-source max --no-crop --downscale 1`, CPU and
  CUDA. The four cuts matched: largest per-shot difference 0.0003 code, per frame 0.0004 code. The
  pooled floored per-shot max vs retail L1 over 82 shots was +66.7 signed, MAE 78.1 (default `max`
  138.9) and 9 under-reads, equal to the spike. The script stays local because its media and
  reference data are corpus-only.
- Odd-anchor case and CPU = CUDA:
  - `analysis::gpu::tests::reduced_set_on_the_gpu_matches_the_cpu_on_odd_crops` covers odd
    anchors and sizes, planar and P010, and consecutive frames. `scripts/cuda-parity.sh` runs it
    and requires exactly one passed test.
  - The `cuda_parity` st2094-10 cases passed on the RTX 4070.
  - On real content every reduced max, min and selected value matched on all 5,841 frames of the
    four cuts.
- Default `.bin` unchanged: the L1 regression gate passed without `--update`. The new estimator
  runs as its own pass and kernel with its own result words.
- Synthetic frozen cases, against an f64 reference: `hdr_analyzer_mvp/tests/reduced_set.rs`.

Resolution: `--peak-estimator st2094-10` measures the ST 2094-10 statistic on PQ input (max-RGB
domain, `--downscale 1` only; anything else is refused). It halves the clean-source L1 max
over-read on the four retail cuts. WS1.6 decides whether it becomes the default.

### 2026-11-09: WS0.2 Retail baseline of the delivered 8.1 RPU (PR #104)

Step: - [WS0.2][corpus] Retail baseline of the delivered 8.1 RPU on main 271b066: the DV- and
  HDR10+-free base layer of the eight Profile 7 MEL dev cuts through mkvdovi, the RPU read back from
  the `.DV.mkv` and scored against retail L1; the hybrid path on the four HDR10+ cuts; HotD against
  the 2026-07-08 cm_analyze v2 output, report-only. Gate: per-cut and pooled bias and MAE of
  delivered and pre-clamp L1 max, avg and min against retail, per frame and per shot, over all
  frames and, for max and avg, above the floor (min has only the ≤ 12 cap); frame counts matching
  on every cut; 0 delivered-vs-clamp mismatches; scene-cut precision and recall; recorded in the
  log with versions and the runner path.

Gate evidence: PR #104 (docs-only; the measurement runs locally). Runner, scorer and outputs:
`~/mkvdovi-work/ws0-2-retail-baseline-2026-11-09/` (`run.sh` parts P/C/S, `score.py`,
`score.md`, `results.json`, `RESULT.md`). Versions (`versions.txt`): main 271b066, mkvdovi 0.8.0
and hdr_analyzer_mvp 0.8.0 (+cuda) from that HEAD, dovi_tool 2.3.4, hdr10plus_tool 1.7.2, ffmpeg
n9.0.2-27, mkvmerge v82.0. Flags: `--analysis-quality accurate`, the rest default; `--hwaccel auto`
chose CUDA. Cuts: the 8 Profile 7 MEL dev cuts with CM v2.9 retail RPUs (HotD S01E06, Alita ×2,
The Shining ×2, Joker: Folie à Deux, Skyfall ×2), 13,074 frames, 118 retail shots.

- Integrity: frame counts equal on every cut (retail = delivered = sidecar `stream_frames`);
  delivered L1 equals the generator clamp of the measured scene L1 on every frame, 0 mismatches;
  all 12 captures print "Verification passed"; the parser reproduces `truth/embedded_l1.csv`
  byte for byte. An independent recompute (`selftest/`, written from the definitions alone)
  agrees with `results.json` to 0.000 code.
- Pooled per shot, delivered (ours − retail, 12-bit PQ codes, bias / MAE): max +143.8 / 146.2
  (7 of 118 shots read low), avg −93.2 / 108.9, min +3.3 / 3.7. Pre-clamp scene: max
  +138.2 / 151.9, avg −222.4 / 238.0, min +116.4 / 116.8. Per frame, delivered: max
  +141.9 / 144.9, avg −149.7 / 176.3, min +2.7 / 3.1. Above the floor equals all for max (retail
  max is ≥ 2081 on every shot); avg above the floor: −159.8 / 180.9 (70 shots).
- Per cut, delivered max per shot: HotD +76.1, Alita airlock +147.6, Alita Iron City +173.7,
  Shining hedge maze +25.5, Shining mountain road +121.0, Joker +245.0, Skyfall Macau +161.7,
  Skyfall Shanghai +130.2. Per-cut frame and above-floor strata of every series are in
  `results.json`.
- Scene cuts (delivered scene refresh against retail, ±1 frame): recall 0.87 (96 of 110),
  precision 0.96 (100 emitted). Missed cuts carry one shot's peak into its neighbour: Shining
  mountain road goes from −106.5 raw to +121.0 delivered with no floored scene.
- Hybrid path (4 HDR10+ cuts, 46 shots): max −67.3 / 79.9, avg −6.1 / 20.0, min +8.5.
- HotD against cm_analyze v2 (2026-07-08 output, report-only): max +92.5 / 92.5, scene avg
  +64.4 / 64.4, scene min +4.3; retail max against cm v2 +16.5 / 26.7.

Review: the pre-PR panel found one P3, fixed (the gate asked for an above-floor L1 min stratum,
which the ≤ 12 cap does not define). Cold review: Codex exec and Codex GitHub, both LGTM.

Resolution: L1 max is the one field where retail is a fair accuracy reference, and the delivered
RPU reads about 144 codes high on it. Retail avg is anchored (2 or 3 distinct values on 6 of 8
cuts; HotD and Joker sit at the 1229 floor), so its errors there are a difference of definition.
Retail min is a constant 0 or 12, so these cuts give no evidence for P10.5. Rerun with
`PARTS="P C S" run.sh` after WS1.5 to compare.

### 2026-11-08: E7.2 An always-on frame-count check (PR #103)

Step: - [E7.2][corpus] An always-on frame-count check. Gate: the item's gates (2) and (3) (the added
  time per file is measured on real files).

Gate evidence: PR #103. Local gates: fmt, workspace clippy (also rustc 1.99.1) and
`scripts/ci/test-gate.sh` (673 passed, only allowed skips). Gate (2), both sides:
`mkvdovi/tests/rpu_count.rs` converts a 48-frame PQ source and a Profile 7 MEL source and logs
`RPU count: 48 RPUs for 48 video frames`, checked against a per-AU read of the output; a run with
`--dovi-input raw` counts through the extracted stream. Gate (3): a `dovi_tool` shim that injects no
RPU (0 for 48), one that cuts the 48th RPU from every count (47 for 48), and a reused output without
RPUs each fail the run, remove the output and keep the source; the fake-tool tests add more RPUs
than frames and an uncountable output. All 8 integration tests fail on `main`. Added time per file
(release build, `~/mkvdovi-work/e7-2-rpu-count-2026-11-08/RESULT.md`): a one-hour UHD HLG episode,
8.29 GB and 86,275 frames, took 20 s with dovi_tool 2.3.4 reading the MKV directly (3.5 % of a run
with fresh CUDA analysis) and 66 s under `--dovi-input raw`, 40 s of it ffmpeg's 8.3 GB temp copy of
the video; a 1.85 GB, 300-frame dev cut took under 1 s (output in the page cache). Review: the
pre-PR panel found five P3 defects, all fixed: a failed count kept the sealed stream the mux took,
so a resumed run muxed the same bytes into the same failure (now withdrawn; a third-run test proves
the recovery), one untested side of the comparison, an untested MediaInfo frame count, the raw-path
timing and a missing TESTING.md skip entry. Codex plan check: three P2 concerns, applied (fail
closed, MEL tests, resume tests). Cold review: Codex exec and Codex GitHub, both LGTM.

Resolution: `pipeline/rpu_count.rs` runs after `timing::deliver` on both mux paths. It takes the
frame count from the timing check's packet read (else ffprobe, else MediaInfo) and counts the
output's RPUs by start code. The direct MKV read decides only when it matches; otherwise the
extracted video stream decides. A differing or unreadable count removes the output, withdraws the
mux input and fails the run. The direct-read-then-ffmpeg fallback is the pattern E7.1 asks of the
input-side steps.

### 2026-11-07: E7.3 Keep the source's video timestamps in the mux (PR #101)

Step: - [E7.3][desk] `mux_output` muxes the Annex B stream without the source's video timestamps
  (`mkvdovi/src/pipeline/deliver.rs:176`): a VFR source comes out at a constant rate, and a video
  start of 2000 ms moves to 0 while the audio keeps its own (found by P15.3's tests). Gate: tests
  with a VFR source and a non-zero video start show the output's video pts equal the source's,
  and the bitstream stays bit-identical; an always-on check of the output's video start and
  duration against the source's meets the item's gate (3).

Checked 2026-11-07 @3c65cdd (moved from the item): E7.3 has a second mux site of the same shape (no
`--timestamps`): the MEL fast path's `mux_hevc_with_original`
(`mkvdovi/src/pipeline/dovi_steps.rs:255-292`), beside `deliver.rs:167-176`; fix both.

Gate evidence: PR #101. Local gates: fmt, workspace clippy and `scripts/ci/test-gate.sh` (657
passed, only allowed skips). `mkvdovi/tests/mux_timing.rs` converts a VFR source (24 then 30 fps
after a 500 ms gap), a source whose video starts at 2000 ms and a Profile 7 MEL source from
2000 ms. The output's video pts equal the source's packet for packet, and its slice NAL units
equal the source's. A late start keeps the source's default duration, and its non-DV source is
deleted only after the check passed. An mkvmerge shim that drops `--sync` and `--timestamps`
makes the run fail, removes the output and keeps the source (gate (3)). A failed ffprobe timing
query gives an unchecked run that keeps the source. All five fail on `main` (video at 0 ms against
the source's 2000 ms; a VFR frame at 1000 ms against 1500 ms). The check compares every frame time,
so the start, the frame count and the span; the last frame's own duration is not compared (Gemini
P2 note). Review: the pre-PR panel found three P3 defects, all fixed: a whole-millisecond
timestamps file gave 23.976 fps a 42 ms default duration (now snapped to the source's frame-rate
grid, 41708333 ns), a missing libx265 skip and an untested source-kept branch. Cold review: Gemini
alone, LGTM, in place of Codex (quota paused, owner direction).

Resolution: `pipeline/timing.rs` `deliver` muxes both sites with `--sync` (constant rate) or a
timestamps v2 file (variable rate), checks the output's frame times against the source's within
1 ms, retries a constant-rate miss once with the file, and fails the run on a mismatch; a source
whose times cannot be read (no ffprobe, not Matroska) is muxed unchecked and kept.

### 2026-11-07: Direction after two outside reviews; ST 2094-10 reduced-set spike (no PR)

Why: the owner had two outside models review the project (Gemini 4 Argon, then GPT-6 Astra on
Gemini's answer) and asked which of their ideas belong in the plan, and how the licensed
`cm_analyze` can help. Every claim was checked against the repo and primary sources (four
verification agents, an Opus refuter on the draft; the Codex second opinion did not run, usage
limit). Evidence and the full recommendation: `~/mkvdovi-work/st2094-reduced-set-spike-2026-11-07/`
(`DIRECTION.md`, `results/`).

- **Standard.** SMPTE ST 2094-10:2021 §6.1.2 (normative, free at pub.smpte.org): L1 min, average
  and max are taken over a "reduced pixel set": non-overlapping 2×2 blocks from the processing
  window's top-left, each the component-by-component average of its pixels (partial blocks at the
  edge average only the pixels inside). §6.1.3: the minimum should be the lowest PQ minRGB. Neither
  ST 2094-10 nor ST 2094-1:2016 (§4.11 maxRGB) says whether the average is taken in linear light or
  on PQ codes; §4.1 PQ-encodes maxRGB after forming it, and Annex B.3 (informative) takes linear-light
  input. ETSI TS 103 572 V1.3.1 §4.3: the L5 offsets "specify the selected pixels"; L4 is a
  temporally filtered mean and spread of PQ max-RGB that resets at scene cuts. The analyzer
  measures single pixels (`hdr_analyzer_mvp/src/analysis/frame/mod.rs:333-407`). The 2026-10-03
  spatial tests (WS1 below) tried minima and a prefilter, never the standard's 2×2 mean.
- **Spike.** Control: the recomputed per-pixel max-RGB matches analyzer 0.8.0 framestats within
  5e-5 code on every frame of four retail cuts (Alita ×2, Skyfall ×2; P7 MEL, CM v2.9 RPUs; no
  `cm_analyze` output opened) and reproduces `l1_diff`'s per-shot bias. Over 82 shots, per-shot L1
  max against retail L1, mean signed / MAE: raw +127.4 / 147.1; 2×2 mean on PQ codes (A)
  +54.3 / 86.1; 2×2 mean in linear light (B) +56.8 / 88.0. Floored at 2081 like the generator: raw
  +135.6 / 138.9, A +64.4 / 76.0, B +66.7 / 78.1. Shots below retail, floored: raw 5, A and B 9
  (largest −131 codes); unfloored 7 and 11. Per cut, floored, under B the bias falls 148→54,
  162→84, 162→86, 108→58; the rest stays unexplained.
  With quad-shared chroma A is exactly the mean of per-pixel max-RGB, so it leaves the average
  unchanged. Synthetic highlights: aligned 2×2, 8×8, 32×32 and flashes keep 3534 under A and B; a
  2×2 specular off the block grid reads about 2111 (A) or 3225 (B). Grain: the dark twin's excess
  falls from 107 to 66–69 codes; the snow twin's clean side clips, so it does not inform.
- **Open observation, no step.** On the unfloored shots of Iron City and the Shanghai fight (15
  each) the retail average sits on average 191 (Shanghai) and 238 (Iron City) codes above the
  analyzer's mean (both CM v2.9; the
  shot lists come from scene-refresh flags and are unchecked); HotD matched `cm_analyze` v2 within
  +16.5.
- **Lead for the rest of the over-read.** Retail L1 is measured on the master, before the 4:2:0
  encode, whose ringing raises the base layer's peak. Chroma reconstruction is ruled out
  (VALIDATION §7: 9 to 11 codes); shot-aggregation rules were rejected in WS2.
- **Owner decisions.** (1) L1 max targets the ST 2094-10 statistic, averaged in linear light (B):
  it fits retail as well as A (within 3 codes pooled) and loses about 300 instead of 1400 codes on
  an off-grid speck; this amends the 2026-10-17 WS1 rule (synthetic truth is the standard's value).
  (2) `cm_analyze` stays score-only: holdouts without retail Dolby Vision, and a report-only score
  of a frozen estimator; never a choice between variants. Holdout confirmation uses retail L1
  (unseen Skyfall and Joker cuts), as P9 did. (3) E7.3, then E7.2, go ahead of P9.4; a failed
  frame-count or timestamp check keeps the source. (4) L1 min splits from P10.3 into P10.5 with an
  owner gate after WS6.11, since libplacebo does not read L1 min.
- **Roadmap changes.** New: WS1.5 (opt-in estimator), WS1.6 (default), P10.5. Changed: the WS1
  gate and WS1.1/WS1.3 wording, the E7 gate (3) and E7.2/E7.3 gates, P10.3, WS8.4, the WS2 L4
  note, Priorities (owner direction, "Kept by decision", entries 3 and 9), the Release plan.
- **Notes, no step.** FEL_PLAN gate 3 gets the P14 canary as C9 evidence (the hold stays).
  ColorVideoVDP-tm (Chen et al., SIGGRAPH 2026) adapts the metric to tone mapping, but its code
  needs the unreleased cvvdp 0.6.0 and has no licence; WS7.2 uses the released 0.5.7 (MIT).
  Dolby's metadata page (2026-10-17) names CM4+ / Dolby Vision 2 levels (L15, L18, L11x) and calls
  the RPU format proprietary; field layouts exist only in community code citing a non-public Dolby
  spec, so the non-goal stands. Dolby's WO2021247670A1 family (granted in US, JP, KR, CN) claims
  smoothing and half-size decimation before metadata in an editing pipeline; ST 2094-10 carries
  Dolby and InterDigital patent statements; no freedom-to-operate review (PROVENANCE).
- **Assessed, not adopted.** Fitting anything to `cm_analyze` output (PROVENANCE). 4×4 tile order
  statistics with "zero loss" (a 2×2 mean already loses 300 to 1400 codes off-grid). IPT/LMS peak
  domain (the standard defines maxRGB). L4 as an L1 damper (L1 is shot-constant in the retail
  RPUs). A rewrite of linear-interpolation pieces (the E15.1 refusal stays). Automatic L2/L8/L10
  trims (WS4 stays deferred; Dolby calls trims optional). Per-shot XML (WS5, with R2). CameraVDP
  (needs a calibrated camera rig). A learned shot detector in the analyzer (TransNet V2 and AutoShot
  are MIT, at most an offline baseline). A Wasserstein/CDF scene distance (the bins are unequal).
  P14 secant chroma (a comparison only, if P14.1 is built). Already planned: E4.1, E4.3, E4.4, E2.2,
  P3.1, WS7.1 (ST 2094-10 curve), WS2.2, E7.1, E7.3; the CUDA decode overlap is noted in
  `docs/CUDA_PIPELINE.md` "Possible next steps".
- **Moved from the roadmap (budget).** P9: both HDR10+ Profile A discs (Alien, Alita) carry MaxSCL
  0 on every frame, but the percentile distribution (99th percentile 90 to 129 nits per scene on
  Alita) and the average are present. A peak taken from MaxSCL is unusable on such sources, so the
  pixel fallback is required, not optional; whether the percentiles can stand in is open. WS6
  (Checked 2026-10-25 @3c0c913): `canary_mapping` moved to `dovi84_composer/src/canary.rs:18`
  (E16) and still only offsets constants; the ladder's gain composers live in the local `ws6ladder`
  evidence crate (`~/mkvdovi-work/ws6-slope-ladder-2026-10-18/`, `run.sh`), so a probe built there
  keeps the PR docs-only (touching `dovi84_composer/src/` adds CUDA parity and the L1 gate).
  Pre-register the fit's residual limit and an inconclusive outcome (the intercepts differ by one
  code); fix the picture mode (ladder Cinema, canaries Cinema Home; log 2026-10-22). No `spotread`
  in WSL. WS6, the `code / 1023` question (2026-10-06, answered 2026-10-29): do devices evaluate the
  8.4 composer at `code / 1023` (as libplacebo and the `bt2100` fit) or at the spec's `code / 1024`?
  Under the latter `bt2100` is 5.9 codes off neutral, probably too little to see on a neutral ramp,
  so the test needs a pattern that separates the two. A `code / 1024` answer means a refit (new
  composer and RPU). The P8 canary test (2026-10-13) does not answer it.

### 2026-11-06: P15.5 Manifest for an FFmpeg-cut open-GOP file (PR #100)

Step: - [P15.5][corpus] An FFmpeg stream-copy open-GOP cut whose RASL pictures have negative MKV
  timestamps gets no pts, so `mkvdovi manifest` refuses it; the conversion accepts it. Gate:
  such a cut gets a manifest whose RPUs equal the conversion's, or a test pins the refusal as
  decided in `docs/PLAYBACK_MANIFEST.md`. Needs: P15.3.

Owner decision (2026-11-06): keep the refusal and name a remedy, rather than add a Matroska
block-timestamp reader to the analyzer. Gate evidence: PR #100. Local gates: fmt, workspace clippy,
`scripts/ci/test-gate.sh` (only allowed skips) and `l1-regression`. Two new tests use an FFmpeg
stream copy of an open-GOP x265 cut with one RASL picture:
`ffmpeg_open_gop_cut_is_refused_and_its_mkvmerge_remux_matches_the_conversion`
(`mkvdovi/tests/playback_manifest.rs`) and
`an_ffmpeg_open_gop_cut_is_refused_on_import_and_its_remux_imports`
(`mkvdovi/tests/playback_manifest_rpu.rs`). They pin the refusal and its remedy on the measured
and `--rpu` paths, and check that the measured run keeps the `.bin` and sidecar but writes no AU
table. The `mkvmerge -o` remux keeps every packet payload in decode order, and its manifest rebuilds
the cut's conversion RPUs AU for AU. The measured test fails on the parent's message. Real content:
the remux of the dev cut d3 (FFmpeg-made, 2 RASL pictures at -42 and -41 ms) got a manifest
(18 shots over 1445 pictures). On synthetic cuts with two or three RASL pictures, FFmpeg n9.0.2
writes two of them with one timestamp, so the remux is refused for a duplicate pts. The message
then names a new `mkvmerge --split` cut. A pre-PR skeptic reproduced the one-RASL fixture with
Ubuntu's FFmpeg 6.1.1 and x265 3.5, the CI toolchain. Review: the pre-PR panel found no defect
(two P3 claims refuted); Codex exec and Codex's GitHub review: LGTM.

Resolution: the analyzer's no-pts refusal (`au_table.rs` `AuRecorder::observe_packet`) names the
cause, the mkvmerge remux and the `--split` fallback; P15 has no open step. Open idea, not a step:
refuse before the measurement pass, which today runs in full before the refusal.

### 2026-11-06: P15.4 `mkvdovi manifest --rpu` import (PR #99)

Step: - [P15.4][gpu] `mkvdovi manifest --rpu`: an imported `RPU.bin`, accepted only when it rebuilds
  byte for byte from the manifest. Gate: a good file accepted; a wrong composer, a wrong count
  and per-frame trims refused, naming the first differing AU. Needs: P15.3, E15.1, E15.2.

Gate evidence: PR #99. Local gates: fmt, workspace clippy, `scripts/ci/test-gate.sh` (only
allowed skips) and `tool:rpu_builder_check`. `mkvdovi/tests/playback_manifest_rpu.rs` imports the
`dovi_tool extract-rpu` output of real `--keep-source` conversions. A PQ source with B-frames, a
letterbox with CM v2.9 and with other trims, L9 and L11, and HLG under bt2100 and preset are each
accepted. The player's path over each manifest rebuilds the conversion's RPUs AU for AU, and the
parameters equal those of a measured manifest of the same source. The same test refuses a missing
or extra RPU, a per-frame L2 trim, a per-frame L1, a changed L6 and a wrong HLG composer, naming
the picture and its AU (decode index from ffprobe's packet order), plus the E15.1 abort fixture
without an abort. `mkvdovi/src/pipeline/manifest/import/tests.rs` covers the presentation-to-decode
map past a non-picture AU, the first differing picture, both RPU.bin forms (with and without the
`7C 01` NAL header), zero bytes before a start code, the V29/V40 average floors and the generator
clamp range. Each of these tests fails on the mutant it guards.

Owner decisions (2026-11-05): the parameters come from the RPU itself (the analyzer runs
`--au-table-only`), and the coverage class is `approximate`. Found while building: `dovi_tool`
writes RPUs without the `7C 01` NAL header. Review: an ad hoc 3-lens panel found that the guard
skipped NAL-header RPUs (P1, fixed: the guard now checks the parsed slice), plus four test gaps
(fixed). The pre-PR panel found a misleading clamp diagnostic (P3, fixed). Codex exec and Codex's
GitHub review: LGTM (both first hit usage limits and were rerun).

Resolution: `mkvdovi manifest --rpu` writes an `rpu-bin` manifest (`producer.rpu_bin_sha256`,
null sidecar fields) only for an RPU.bin it reproduces byte for byte; P15.5 stays open.

### 2026-11-05: E15.2 Extend the guard past the mapping (PR #98)

Step: - [E15.2][desk] Extend the guard (`mkvdovi/src/rpu_guard.rs`) past the mapping: the crate allocates
  `num_ext_blocks` (CM v2.9, v4.0) before it reads the blocks. Gate: such RPUs get an error where
  the crate aborts; Profile 7 NLQ data is walked. Needs: E15.1.

Gate evidence: PR #98. Local gates: fmt, workspace clippy and `scripts/ci/test-gate.sh` (only
allowed skips). The walk now follows the Profile 7 NLQ data and the DM payload (compressed or
full, CM v2.9 then v4.0), also under `use_prev_vdr_rpu_flag`, up to the last non-zero byte as the
crate reads it. Fixtures come from the crate's own writer (real CRC): P8.1 CM v2.9 and v4.0,
Profile 7 with non-zero NLQ data, compressed DM and a reused mapping. A `catch_unwind` on the crate
proves each refused case panics: `an_extension_block_count_is_an_error_where_the_crate_panics`
(2^62 blocks in each CM version of each layout) and
`a_block_length_the_crate_cannot_read_is_an_error_where_it_panics` (L8 26, L9 18, L10 22 bytes:
`unreachable!` in `required_bits`). `valid_dm_payloads_pass_and_the_walk_ends_at_the_crc` shows the
walk ends at the CRC on every layout, the Profile 7 NLQ one included. Counts above a ninth of the
bits left are refused; counts and cut-short blocks the crate errors on stay its error. Mutations
of the DM walk, the NLQ walk, the reuse path, the trailing-zero trim, the length check and the
count bound each fail a test.

Review: the pre-PR panel found the L8/L9/L10 length abort (P1, fixed) and the loose count bound
(P3, fixed). Codex exec and Codex's GitHub review: LGTM. The crate's reserved-block allocation is
unreachable in 3.4.0 (`ensure!(false)` first), so the step no longer names it.

Resolution: source RPUs whose DM payload `dolby_vision` 3.4 would abort on are refused with the
E15.1 error; E15 has no step left.

### 2026-11-05: E15.1 Pre-scan source RPUs for the unparseable piece (PR #97)

Step: - [E15.1][desk] Pre-scan each source RPU's data mapping for that piece before `parse_rpu_file` in the
  three functions, and return an error instead; re-check the scan when the crate is bumped. Gate: a
  unit test with an RPU carrying such a piece (built bit by bit, since the crate's writer panics on it
  too) gets an error from each of the three functions where the parent panics; a multi-file run
  continues with the next file; the existing mkvdovi tests pass unchanged.

Gate evidence: PR #97. Local gates: fmt, workspace clippy and `scripts/ci/test-gate.sh` (only
allowed skips). `mkvdovi/src/rpu_guard.rs` walks each source RPU's header and data mapping with
the crate's bit reads before `parse_rpu_file`. Bit-built fixtures (`rpu_guard/fixtures.rs`,
committed as `mkvdovi/tests/fixtures/linear_interp_RPU.bin`) put the piece in each component,
after MMR pieces, in a second piece, with Profile 7 NLQ and with float coefficients; a
`catch_unwind` on the crate proves each one panics, and the guard returns an error naming the
RPU. `rpu_check::tests::a_linear_interpolation_piece_is_an_error_not_an_abort` (classify, analyze)
and `a_refused_window_fails_the_sample_even_beside_a_good_one` (`sample_rpu_windows`) fail on the
parent behaviour. `mkvdovi/tests/source_rpu_abort.rs` runs two files with `dovi_tool` and
`mediainfo` shims: the run reaches the second file and ends normally, and the HDR10-tagged second
file is refused instead of "Detected: HDR10". Valid RPUs (8.1 CM v2.9/v4.0, 5, 8.4 preset and
bt2100) pass and parse unchanged. `cargo mutants --in-diff`: survivors triaged (tests added for
six, nine equivalent, two pre-existing).

Review: the pre-PR panel found the sniff fallback (a refused RPU passed as HDR10; fixed) and the
DM payload allocations (new step E15.2). Codex exec found that one refused window was hidden by a
readable one (fixed); Codex's GitHub review: LGTM.

Resolution: source RPUs that `dolby_vision` 3.4 would abort on are refused with an error, and a
multi-file run continues; E15.2 extends the guard past the mapping.

### 2026-11-05: P15.3 `mkvdovi manifest <input> [--out] [--work-dir]` (PR #96)

Step: - [P15.3][corpus] `mkvdovi manifest <input> [--out] [--work-dir]`; never muxes or deletes.
Gate: VFR, non-zero start and open-GOP accepted; builder RPUs from the manifest equal the
`--keep-source` output byte for byte for 8.4 bt2100 and 8.1; a different encode and a
mismatched composer rejected; `extra.json` goldens and RPU baselines unchanged. Needs: P15.1,
P15.2, E13.15.

Gate evidence: PR #96. Local gates: fmt, workspace clippy, `scripts/ci/test-gate.sh` (583 tests,
only allowed skips), `clippy-cuda`, `l1-regression`, `tool:rpu_builder_check` and
`scripts/cuda-parity.sh` (PASS) on the RTX 4070 host. `mkvdovi/tests/playback_manifest.rs` builds
the player's RPUs from the manifest and compares them with the `--keep-source` conversion:
`variable_frame_rate_matches_the_conversion`, `non_zero_start_matches_the_conversion`,
`open_gop_cut_matches_the_conversion`, `hlg_bt2100_matches_the_conversion_and_a_preset_pair_is_not_reused`
(8.4 bt2100; the mismatched composer), `pq_with_b_frames_matches_the_conversion_and_rejects_another_encode`
(8.1; a different encode) and `cm_v29_trims_l5_and_measured_light_levels_match_the_conversion`;
the `extra.json` goldens pass unchanged. Real content
(`~/mkvdovi-work/rpu-baseline/p15-3-b6e7ea6/RESULT.md`): all 16 RPU captures equal
`~/mkvdovi-work/rpu-baseline/0.8.0/` (`compare --require-identical-l1` exit 0, `RPU.bin`
byte-identical), and manifest RPUs equal the conversion's byte for byte on five development cuts
(8.1, HLG bt2100 and preset). Review: Codex exec found two defects, both fixed with tests (an
analyzer temp file that is the input; a concurrent writer's manifest temp file); Codex's GitHub
review LGTM with the first one as a P2.

Resolution: `mkvdovi manifest` (`mkvdovi/src/pipeline/manifest/`) measures with the AU table,
reuses a pair only for the same input bytes, composer and sampling, and writes
`<stem>.dvmanifest.json`. Open: a dev cut made by an FFmpeg stream copy, whose two RASL pictures
have negative MKV timestamps, gets no pts and is refused while its conversion works (new step
P15.5); the mux drops the source's video timestamps (new step E7.3).

### 2026-11-05: E13.15 Split `prepare_configuration` by phase (PR #95)

Step: - [E13.15][corpus] Split `prepare_configuration` (`mkvdovi/src/pipeline/config.rs`, 211 lines) by
phase. Gate: the mkvdovi gate.

Gate evidence: PR #95. Local gates: fmt, workspace clippy and `scripts/ci/test-gate.sh` (555 tests,
only allowed skips). The RPU part of the mkvdovi gate: 16 captures with the branch build (5 default,
2 `--mdfix`, 1 `--hlg-composer preset`, 8 HDR10+ with no flag), compared with
`~/mkvdovi-work/rpu-baseline/0.8.0/` by `~/mkvdovi-work/rpu-baseline/e13-15-addc604/run-e13-15.sh`.
Every `compare --require-identical-l1` exits 0, every `RPU.bin` is byte-identical, and mkvdovi's own
log lines match, so the messages kept their order. `e13-step5/`, which the gate named before, holds
only analyzer `.bin` captures, so the gate now names `0.8.0/`. Review: Codex exec LGTM; Codex's
GitHub review hit its usage limit and gave no review.

Resolution: `prepare_configuration` is a coordinator over seven helpers in `config.rs` (CM v4.0
config, HDR10+ peak advisory, fresh sidecar load, hybrid combine, L5 offsets, profile choice, source
range); the `extra.json` write and commit stay in it. P15.3's `Needs: E13.15` is met. Open: no test
reaches the non-hybrid refusal arms through `prepare_configuration`, here or before the split.

### 2026-11-05: AetherEngine review, six new steps (no PR)

Why: the owner asked what AetherEngine (`superuser404notfound/AetherEngine` at `a6fbf0a1`, a
Swift playback engine for Apple platforms) does with HDR10, HDR10+ and HLG, and whether any of it
would help this project. It plays those formats as they are and never generates an RPU from a
non-DV source, so it has nothing for our measurement or L1. Seven ideas were assessed, one agent
each, plus a critic; the code references below were checked against both trees. AetherEngine is
LGPL-3.0 and this repo is MIT: every step is written from public specs, and no AetherEngine code
or numbers are copied (`docs/PROVENANCE.md`).

New steps and their evidence:

- **WS6.10, WS6.11, per-level pulse test.** AetherEngine proves that a device applies the RPU
  with constant pixels under an RPU that alternates, and a null-RPU control
  (`Probes/DolbyVisionPulse/`, `Scripts/gen_pulse.py`). We cannot test L1 min, L2, L3, L5, L6, L8,
  L9 or L11 in libplacebo, and the P8 and WS6.6 canaries each answered one question. One pulse
  file per level tells whether the Shield → C9 chain applies our L2 trims, L6 and L11, which
  decides how much the deferred L2 trims work and P12 matter. The test pattern's base layer is
  encoded once as a test asset; mkvdovi is not involved. Their quarter-stop threshold (about 300
  PQ codes of L1 movement, `Sources/aetherctl/DvSurvey.swift:114`) has no derivation and is only
  a starting value. Optional: a frame picker in `tools/l1_diff` that lists the frames where our L1
  and trims move most, for viewing. Risk: the Shield may rewrite the RPU, so a steady level may
  come from the player rather than the panel.
- **P9.4, HDR10+ coverage.** `tools/rpu_builder_check/src/payloads.rs:4-7` mirrors
  `hdr10plus_tool` 1.7.2: a frame without its own HDR10+ payload takes the previous frame's in
  decode order. The extracted JSON therefore always has one entry per frame, and the hybrid frame
  count check (`mkvdovi/src/pipeline/hybrid.rs`) cannot see partial coverage. Some discs may carry
  HDR10+ only on scene-start frames, so the corpus is counted before any threshold is set.
  AetherEngine's strict ST 2094-40 validator (`Sources/AetherEngine/Video/HDR10PlusMetadataScan.swift`)
  adds nothing beyond `hdr10plus_tool`'s structural parse.
- **E17.2, the whole DV configuration record in `--verify`.** `mkvdovi/src/verify.rs:83-101` reads
  only `dv_bl_signal_compatibility_id` and only for HLG sources; nothing checks the profile,
  level, RPU, BL or EL flags, or ID 1 for PQ outputs. AetherEngine's DV route needs exactly these
  fields (`docs/formats.md:285-305` there). mkvmerge's out-of-band hvcC already meets its other
  container rules, so no hvcC rebuild or level cap is planned: either would change a bit-exact copy.
- **P6.3, a Profile 8 record against its RPU.** `mkvdovi/src/metadata/format.rs:55-56` returns
  `DolbyVisionP8` on the MediaInfo string alone; Profile 7 is checked against the RPU
  (`probe_profile7_kind`), and every other case goes through `sniff_dolby_vision_rpu`, so
  AetherEngine's #532 case (a Profile 5 record over a P7/P8 RPU) and the recordless Profile 5 are
  already handled. "profile 8" also matches 8.2 (SDR base), which under `--mdfix` fails late, not by
  name. DV inputs keep their source, so no file is at risk.
- **P6.4, HDR Vivid.** No detection exists (`rg -i 'vivid|cuva'` finds nothing). A CUVA T.35 SEI
  (country 0x26, provider 0x0004, oriented code 0x0005) on an HLG or PQ base would be dropped
  without a word. Count a hit only for a complete message with zero trailing bits, as
  `Sources/AetherEngine/Video/HDRVividMetadataScan.swift` does, to avoid false positives.
- **FEL (bullet only, the item stays on hold).** `Sources/AetherEngine/Diagnostics/FelResidualMeasure.swift`
  composes each frame with and without the residual and reports diff share, mean, signed mean,
  p99, the share at ≥ 2 and ≥ 4 codes and four luma bands. That is close to FEL_PLAN §5d, in 12-bit
  codes instead of their 10-bit. `Decoder/DualLayerPictureAlignment.swift` pairs BL and EL by POC
  display slot, an open point of FEL_PLAN §6. Their Metal composer computes in float with FMA
  and is tested against its own CPU model, so it is not the integer reference §6 asks for.
  `tools/fel_gpu/` (untracked) holds only `__pycache__/*.pyc` and a `.venv`; its source is gone.

Not taken: alternative-transfer SEI HLG detection (#839 there) is already in place
(`hdr_analyzer_mvp/src/ffmpeg_io.rs:497-503`, `mkvdovi/src/metadata/format.rs` frame-level
fallback, the #43 work); an RPU CRC guard (our parsers already fail visibly); SDR preview stills
(BT.2390 or Hable), which cannot show what the C9 does with L1.

Moved from the P9 item in `ROADMAP.md` (verbatim):

- **Plan:** opt-in hybrid mode (scene list = union of HDR10+ starts and the analyzer's cuts, peak
  per piece from HDR10+; average, minimum and L5 from pixels),
  scored on the development tier before any default change, with a pixel fallback for missing or
  implausible HDR10+ statistics. The panel peak is still not passed as a trim target, and
  suspicious scene peaks still only warn.
- **Gate:** met (PR #84). Step 1's gate (owner, 2026-10-17), done: score the four
  holdout cuts with retail DV L1 (`q-alita-01/02`, `q-the-shining-01/02`) against it; Alien and
  Deadloch stay unseen. Pre-registered rule: hybrid becomes the default if the average's pooled
  clamped MAE (above the floor and over all frames) is lower than today's HDR10+ path, and the
  per-frame MAE of L1 max and of L1 min against retail is not higher than today's path; the owner
  confirms the flip. Done 2026-10-17: PASS on every clause, flip confirmed for the minor after
  v0.7.0.

### 2026-11-05: P15.2 `dovi_rpu_builder::manifest` (PR #93)

Step: - [P15.2][desk] `dovi_rpu_builder::manifest`: schema, strict parse, `AuMatcher`, params round
trip. Gate: unit tests on both sides of every rule, including the seek wait for an IRAP;
`tool:rpu_builder_check`; the Android check.

Gate evidence: PR #93. The unit tests in `dovi_rpu_builder/src/manifest/tests.rs` cover the
refusing and the accepting side of each parse and `validate()` rule, and the matcher's seek wait
(`after_a_seek_the_matcher_waits_for_an_irap`, `a_seek_to_an_irap_with_other_bytes_is_rejected`,
`a_wrong_size_while_waiting_for_an_irap_is_rejected`). `tests/manifest_params.rs` shows that RPUs
built through a parsed manifest equal every non-canary `dovi_tool` 2.3.4 fixture byte for byte.
Local gates: fmt, workspace clippy, `scripts/ci/test-gate.sh` with only allowed skips, and
`tool:rpu_builder_check`. The Android check is CI's `rpu-builder` job on PR #93. The review fixed
two P1s: the size check before the IRAP, and `validate()` applying the track and digest rules.

Resolution: the manifest schema, parser and matcher are in the crate the fork links. P15.3's
`Needs: P15.2` is met.

### 2026-11-05: P15.1 Analyzer AU table (PR #91)

Step: - [P15.1][gpu] Analyzer AU table (`--au-table`, `--au-table-only`, token `au-table-v1`). Gate:
tests red on the parent for CFR with B-frames, VFR, a non-zero start, an open-GOP cut, chunk
digests (oracle `mkvinfo`), and refusals (laced, missing or duplicate pts, two video tracks, a
stale table); the L1 regression unchanged; CPU and CUDA tables equal in `cuda-parity`.

Gate evidence: the tests and the L1 part ran in PR #91, as listed in its body. The new tests in
`hdr_analyzer_mvp/tests/au_table.rs` use `mkvinfo` as the oracle. `scripts/ci/test-gate.sh` had
526 passed with only allowed skips, and `scripts/ci/l1-regression-gate.sh` showed L1 unchanged
without `--update`. CI also ran on PR #91. The pending part, `scripts/cuda-parity.sh`, passed on
2026-11-05 on the RTX 4070 WSL2 host, on `main` with PR #91 merged. All 20 CPU/CUDA cases matched:
PQ, HLG with the preset and bt2100 composers, crop detection, `--no-crop` and the robust
estimator. Each had a byte-identical `.bin` (242 frames, 139,500 bytes) and equal sidecars. The
MKV clips also ran with `--au-table`, and the CPU and CUDA AU tables were equal apart from
`sidecar_sha256`. Every CUDA run analyzed its 242 NVDEC frames in place, with none downloaded
to host memory. Log: `~/mkvdovi-work/p15-1-cuda-parity-2026-11-05/` (local only).

Resolution: NVDEC decode gives the same AU table as software decode, so P15.1 is done. P15.2 can
start, and P15.3's `Needs: P15.1` is met.

### 2026-11-04: P14 dynamic-contrast prototype (no PR; local branch `exp/dynamic-contrast`)

Why: on a very dim CM v4.0 web series the owner found the picture dull, and LG's Dynamic Contrast
brought it to life. Its keyframes peak at a median 64 nits with a median frame mean of 1.9 nits;
its L1 sits on the CM v4.0 floors (max 2081, avg 1229) on every frame, and L1 + 2 × (L3 − 2048)
reconstructs the measured values (median peak 66 nits against 64, average 567 against 555 codes).

- **Device:** an 8.1 canary (both chroma polynomial constants −1/16, luma identity) turned the
  picture green on the LG OLED C9 in Wholphin and Nuvio over Jellyfin, so the C9 applies
  non-identity 8.1 reshaping, not only 8.4.
- **Design** (`tools/dyncon_proto/design.py`): per shot, anchors from the luma histogram (p0.5,
  p50, p99.9; neighbouring shots blended 2:1:1); a shadow anchor at 40 % from black to mid stays
  identity; mid gain `1 + s·(clip((12/mid)^0.6, 1, 2.5) − 1)`, highlight gain
  `1 + s·(clip((400/hi)^0.7, 1, 3) − 1)`, highlights never lowered; strength fades from full at a
  shot luma APL of 6 nits to none at 30 (the larger of own and blended APL); a smoothstep lift
  fade meets the identity tangentially at 1000 nits or above (it widens until its slope stays at
  or above 0.25). Fitted to a C1 order-2 luma spline on 9 pivots with penalty refits; chroma MMR
  order 1 scales Cb/Cr by the curve's PQ slope (clamped 0.8 to 1.8). L1/L3 are the effective
  statistics mapped through the curve, floored at 2081 and 1229 with L3 always written (the
  CM v4.0 source RPUs it edits) or at 819 without L3 (CM v2.9). Input: per-shot 1024-code Y
  histograms of every uncropped frame scaled to 1080p (`yuv420p10le`), and a P8.1 source RPU
  whose reshaping is the identity on every frame; it refuses any other.
- **Guards**, checked on the written polynomial over codes 64..940 at 1/8-code steps: at most
  1.5 codes below the identity, slope ≤ 2.5, no reversal; a failing shot backs off in strength
  and finally gets the identity. Four 3-minute test cuts (the dim series, a space documentary,
  a UHD action remux, a sci-fi film; 289 shots): all pass at strengths 0.6 and 0.85 without
  backing off; populated-range fit error median 3.7, p95 6.4, max 8.4 codes.
- **Effect at 0.6** (median shot, luma): the dim series mid 1.0 → 1.9 nits, p99.9 47 → 103 nits;
  the documentary mid 3.2 → 4.7, p99.9 124 → 169; the remux unchanged (mid 13.5 nits); the
  sci-fi film mid 0.36 → 0.50, bright shots unchanged.
- **RPU-only variant** (curves from L1/L3 alone, for in-player use): leave-one-title-out its
  curves missed the histogram curves by 15 to 42 codes (median shot), mid output off by 0.06× to
  12×. The documentary has 80 % and the sci-fi film 51 % of shots on the average floor without
  L3, so the RPU does not record how dark they are.
- **Reviews:** four Codex rounds (gpt-6.1-sol, read-only), the last with no defect across 289
  shots after its two P2s were fixed; an Opus visual panel judged dim interiors improved with
  no banding, slightly more visible grain in lifted shadows, and some loss of mood on mid-toned
  hazy shots. Its "crushed blacks" on near-identity frames did not reproduce (≤ 1.4 codes).
- **Owner verdict on the C9:** strength 0.85 is best on the dim series; the documentary and the
  remux showed little difference, as intended. Wanted only for a few dull titles (P14 scope).
- **Pitfalls:** FFmpeg `format=gray10le` expands limited-range luma (64..940 → 0..1023); use
  `yuv420p10le` and read Y. Raw output without `-fps_mode passthrough` duplicated a frame at a
  timestamp gap. Jellyfin's internet metadata renamed test files after real films ("Original",
  "A2 medium"), so test files carry code names.

### 2026-11-03: E10.1 The check against retail RPUs (PR #87)

Step: - [E10.1][corpus] The check against retail RPUs. Gate: the item gate.

Gate evidence: the item gate asks retail RPUs of 4000-nit masters which scaling the reference uses.
PQ(4000 nits) = 0.902572 gives `source_max_pq` 3696.03 → 3696 with ×4095 and 3696.94 → 3697 with
×4096; `source_min_pq` (0.005 nits) is 62 either way. Nine retail 4000-nit masters all carry 62 and
3696, read from frame 0 with `dovi_tool` 2.3.4 `info`: eight UHD disc remuxes (10 Cloverfield Lane,
First Man, Joker, Mission: Impossible Ghost Protocol, Obsession, Saving Private Ryan, The Invisible
Man, The Substance; Profile 7 MEL and FEL), streamed 48 frames each from the Oracle host's library
over SSH, and the two The Shining dev-corpus cuts (`truth/RPU.bin`). Twelve 1000-nit masters (disc
and streaming, Profiles 5, 7 and 8) read 3079, which both scalings give. Results and the probe
script: `~/mkvdovi-work/e10-1-retail-rpu-2026-11-03/` (local only). The diff is docs-only, so the
cargo gate was skipped (`gate-skip`); CI on PR #87.

Resolution: ×4095 stands, so the analyzer and `dolby_vision::utils::nits_to_pq_12_bit` already
match the reference and no one-code fix is due; `docs/CM_ANALYZE_PARITY.md` records the result.
Both Codex review surfaces hit the usage limit; the cold review was Gemini's, by the owner's choice
(LGTM).

### E10: L1 code scaling (moved from the roadmap)

- **Status:** Done: retail RPUs use ×4095, the analyzer's and the generator's scaling
  ([log](ROADMAP_LOG.md), 2026-11-03, PR #87); no step open, no code change.
- **Gate:** retail RPUs of 4000-nit masters, where the two scalings differ (`source_max_pq` 3696
  against 3697), show which one the reference uses; ×4096 → a one-code fix in analyzer and
  generator conversion, otherwise close (owner, 2026-10-17).
- [E10.1][corpus] The check against retail RPUs. Gate: the item gate.
- **Checked 2026-11-02 @f5f1877:** the dev corpus has two 4000-nit masters with retail `RPU.bin`
  (the two The Shining cuts, container mastering 0.005/4000 nits). A ×4096 fix reaches the source
  range (`dovi_rpu_builder/src/params.rs:266` via `metadata/rpu_config.rs:53`) and the HDR10+ L1
  (`dovi_rpu_builder/src/hdr10plus.rs:207`, `pipeline/hybrid.rs:396`), and `dovi_rpu_builder`
  must stay byte-identical to `dovi_tool generate` 2.3.4, so the fix sits before the code step.

### 2026-11-02: P1.1 Decide the CPU fallback default (PR #85)

Step: - [P1.1][corpus] Decide the CPU fallback default. `auto` resolves to `accurate` only with CUDA,
  otherwise `balanced`, which downsizes with `FAST_BILINEAR` at half resolution and averages small
  highlights. Measure the CPU cost of `accurate` and the effect of `FAST_BILINEAR` on L1 max, then
  flip CPU `auto` to `accurate` (the same file then gives the same L1 on any host) or keep
  `balanced` with a visible note. `fast` puts cuts on a 3-frame grid and misses peaks on skipped
  frames. Gate: the item gate (CPU cost of `accurate` and the `FAST_BILINEAR` effect on L1 max and
  MaxCLL measured, forced CPU and fresh analyses, then flip or keep); a flip adds
  `cargo mutants --in-diff`. Between E13 moves.

Gate evidence: the measurement entry below (2026-11-02), with the pre-registered rule applied clause
by clause on all 45 development cuts; on the PR head, `gate` passes; CI on PR #85;
`cargo mutants --in-diff` on the Rust diff caught 9 of 9 (the startup-resolution test
`startup_resolution_sets_accurate_for_cpu_auto_and_keeps_an_explicit_preset` was added for the one
survivor). New tests: `auto_quality_resolves_to_accurate_and_explicit_presets_stay` and the one above;
`analysis_quality_maps_to_analyzer_sampling_args` now expects `auto` at (1, 1). A CPU `auto`
conversion gave L1 identical to an explicit `accurate` run and the measured MaxCLL in L6.

Resolution: closes P1.1 with the flip. `--analysis-quality auto` is `accurate` on every host
(`resolve_analysis_quality`); `balanced` stays selectable; CHANGELOG entry under Changed, marked
Breaking. Found on the way and tracked as E12.2: NVDEC decode with CPU analysis sends P010 frames
through swscale. Codex exec and the GitHub review found nothing.

### P1: CPU analysis default (moved from the roadmap)

- **Status:** Done: CPU `auto` is `accurate` on every host ([log](ROADMAP_LOG.md), 2026-11-02,
  PR #85); no step open. NVDEC decode with CPU analysis is E12.2.
- **Gate:** the CPU cost of `accurate` and the effect of `FAST_BILINEAR` on L1 max and MaxCLL are
  measured (priority 4: measure the CPU default first); then CPU `auto` flips to `accurate` or
  `balanced` stays with a visible note.
- **Checked 2026-11-02 @448c5e8:** measured on all 45 cuts ([log](ROADMAP_LOG.md),
  2026-11-02): the rule flips CPU `auto` to `accurate` (`resolve_analysis_quality`,
  `pipeline/analyzer.rs`), on branch `fix/p1-1-cpu-default`. `FAST_BILINEAR` does not average small
  highlights: it reads them high and low. Found on the way: NVDEC decode with CPU analysis differs
  from software decode, because P010 frames go through swscale; tracked as E12.2.

### 2026-11-02: P1.1 measurement, CPU `auto` flips to `accurate`

Decision rule fixed before the data (approved plan); scripts, logs and per-cut tables in
`~/mkvdovi-work/p1-1-cpu-default-2026-11-01/` (`compare-step1.tsv`, `results.tsv`, `README.md`). All
45 development cuts, both presets, CPU only, with a release-equivalent analyzer (`RUSTFLAGS=""`, no
`cuda` feature, apt FFmpeg 6.1); one analysis at a time on the 16-thread WSL2 host.

- **Cost (clause 1): pass.** The slowest real 4K cut (an HLG nature cut, 25p) ran `accurate` with
  crop at 12.71 fps median over three repeats (12.70 to 12.78) against the 12 fps limit; the other
  timing cuts ran 13.1 to 23.3 fps. `balanced` ran 2.0 to 2.9 times faster. A full 86,275-frame HLG
  episode ran at 18.7 fps. Peak RSS rose from 1.10 GB (5,000 frames) through 1.13 GB (20,000) to
  1.35 GB (86,275), about 3 KB per frame, so about 1.6 GB for 172,600 frames (limit 8.5 GB).
  Advisory: under `taskset -c 0-7` the slowest cut ran 11.41 fps.
- **Harm veto (clause 2): none.** Synthetic peak: `accurate` exact (error 0) on both highlight
  cuts. Crop: no cut where `accurate` is off the authored L5 and `balanced` is not. Shots against
  `truth/shotlist.txt` at ±1 frame: pooled F1 0.8252 (`accurate`) against 0.8266, no cut with fewer
  matches.
- **Flip (clause 3): all three parts hold.** `balanced` overshoots the synthetic 3534-code highlight
  by 258 and 310 codes (MaxCLL 4975 and 5602 nits against 2774). On 37 of 39 real cuts the 95th
  percentile of per-shot |Δ L1 max| on the `accurate` shot grid is 10 codes or more (median 105,
  largest 423); the signed bias is negative on 34, so `balanced` mostly reads low but sometimes high
  (a jet-highlight cut: 3340 against 3088). `accurate` measures MaxCLL, which reaches L6 on
  sources without a stated value; `balanced` falls back to 1000 nits.
- **Resampler:** the per-pixel dump shows the synthetic neutral 2×2 highlight at 3534 becoming one
  3792 pixel at half resolution, brighter than any source pixel, while smooth areas average (1984
  against a 2×2 mean of 2000). So `FAST_BILINEAR` at 2:1 neither averages nor decimates small
  highlights; the separately resampled chroma most likely tints them.
- **Determinism:** sidecars and `.bin` files identical across three repeats, 8 and 16 threads, and
  with or without `--profile-performance`. Crop differed between presets on 5 cuts; with `--no-crop`
  the peak and MaxCLL deltas match the crop-on runs on four of them and move slightly on the fifth
  (p95 131.6 to 134.7 codes), so crop does not explain the peak gap.
- **End to end** (`mkvdovi --hwaccel none`, final RPU): HDR10+ cuts with the default `histogram`
  peak source keep L1 max identical between presets (avg and min within 4 codes); L6 MaxCLL is the
  measured value under `accurate` and 1000 under `balanced` where the source states none. With
  `--peak-source max-scl` (every piece falls back) L1 max moves by up to 505 codes. An HDR10 cut
  without a stated MaxCLL: L1 max up to 49 codes, L6 1208 against 1000.
- **CPU against CUDA, `accurate`:** `.bin` and sidecar identical on three of four cuts. The fourth
  differs on one frame of 1,450: FFmpeg's software HEVC decoder and NVDEC decode that frame
  differently (`framemd5`), so it is a decoder difference, not the analysis.
- **New finding, not fixed here:** NVDEC decoding with CPU analysis (an analyzer without `cuda`
  and `--hwaccel cuda`, which `mkvdovi` passes on an NVIDIA host) differs from software decoding on
  both cuts tested (MaxCLL 194 against 182, 903 against 855): the P010 frames go through swscale even
  at downscale 1 (`hdr_analyzer_mvp/src/pipeline/analyze.rs`, `needs_scaling`). Today's CPU-only
  release binaries take this path on NVIDIA hosts.
- Limits: a corpus chosen as a stress set; cuts understate a title's MaxCLL; one host; retail L1 was
  not used to rank the presets (the `max` peak reads high on clean sources, WS1).

### 2026-11-01: WS1.4 dropped by the owner

Step: - [WS1.4][owner] True target-gamut peaks. Gate: TODO(owner).

Dropped, not done; no gate was ever stated. The madVR v6 peaks `peak_pq_dcip3` and `peak_pq_709`
stay approximated as 99% and 95% of `peak_pq_2020`. Dolby Vision conversion does not read them, so
the approximation only affects a standalone v6 `.bin` used directly by madVR. No step needed WS1.4.

### 2026-11-01: P9.3 Flip the default (PR #84)

Step: - [P9.3][corpus] Flip the default, after the v0.7.0 release PR (Release plan: v0.8.0). Gate:
  `--hdr10plus-l1` defaults to `hybrid` and the old path stays selectable by name; HDR10+ RPU
  baselines are re-captured and every other baseline stays byte-identical; CHANGELOG entry under
  Changed. The checks that today fire on the flag value alone, whatever the input, must not turn
  on for every user, each with a test on both sides: `--legacy-madvr-l1` without `--hdr10plus-l1`
  still runs, and only an explicit `--hdr10plus-l1 hybrid` conflicts with it (`Args::flag_conflict`,
  `mkvdovi/src/cli.rs`; the existing test
  `hdr10plus_l1_defaults_to_hdr10plus_and_hybrid_excludes_legacy_madvr_l1` is extended, not
  flipped); a non-HDR10+ input prints no "applies only to HDR10+ inputs; ignored" line under the
  default (`convert_file`, `pipeline/mod.rs`); an HDR10+ input under `--analysis-quality fast`
  without an explicit flag still converts, through the `hdr10plus` path with a visible notice,
  and only an explicit `hybrid` keeps today's refusal (`hybrid_sampling_refusal`); the same holds
  for a missing or older analyzer, unusable HDR10+ metadata and a failed analysis, each on both
  sides, and a run that changes path inside one fingerprint withdraws the old RPU.

Gate evidence: on the PR head, `gate` passes; CI on PR #84. Tests: the extended
`hdr10plus_l1_defaults_to_hdr10plus_and_hybrid_excludes_legacy_madvr_l1`,
`hdr10plus_mode_defaults_to_hybrid_and_only_an_explicit_hybrid_refuses`,
`the_ignored_hybrid_line_needs_the_flag_and_another_input`, and in `mkvdovi/tests/hdr10plus_hybrid.rs`
`without_the_flag_a_file_that_cannot_take_the_hybrid_converts_from_the_metadata`,
`the_default_is_the_hybrid_with_the_fresh_analysis_of_an_explicit_one` and
`the_fingerprint_follows_the_path_the_file_takes_not_the_flag`. In
`~/mkvdovi-work/p9-3-hybrid-default-2026-10-31/README.md`: the 8 non-HDR10+ baselines and the old
path by name pass `compare --require-identical-l1` against 0.7.0 with equal `RPU.bin` sha256; 8
HDR10+ cuts with no flag have the `RPU.bin` of explicit hybrid. The re-captured HDR10+ baselines are
in `~/mkvdovi-work/rpu-baseline/p9-3-hybrid-default/default/`. Seven mutations of the fallback
paths were caught. CHANGELOG entry under Changed.

Resolution: closes P9.3. Only an explicit `--hdr10plus-l1 hybrid` refuses; without the flag a file
that cannot take the hybrid warns and uses the HDR10+ metadata. `extra.json` is replaced after the
stale RPU is withdrawn, because one fingerprint can cover both paths. `scripts/rpu-baseline.sh`
now records a symlink's real size, so manifests captured through a symlink before this need a new
capture. Codex exec and the GitHub review found nothing. Accepted: a stale analyzer beside a
reusable v6 sidecar takes the metadata path without the flag.

### 2026-10-31: P9.2 Sidecar v6 (PR #83)

Step: - [P9.2][gpu][corpus] Sidecar v6 with a per-frame max for an exact fallback peak, also recording
  the analyzer's resolved `--peak-source` so `check_measurements` can refuse a percentile peak.
  Gate: v6 written with a per-frame max and the resolved `--peak-source`; mkvdovi and
  `tools/l1_diff` accept 1–6; `check_measurements` refuses a percentile-peak sidecar under hybrid;
  the fallback peak equals the per-frame max over the piece; default RPU baselines byte-identical;
  CUDA parity; the L1 gate without `--update`.

Gate evidence: on the PR head, `gate`, `clippy-cuda`, `l1-regression` without `--update`,
`tool:l1_diff` and `cuda-parity` pass; CI on PR #83. `hdr_analyzer_mvp/tests/synthetic_accuracy.rs`
and `tools/l1_diff/tests/open_gop.rs` cover v6 and the accepted versions, and
`hdr10plus_hybrid_reanalyzes_measurements_older_than_sidecar_v6` the re-analysis. On d8e2b58
(`~/mkvdovi-work/p9-2-sidecar-v6-2026-10-31/README.md`): 9 default-path captures pass `compare
--require-identical-l1` and their `RPU.bin` sha256 equals 0.7.0; 8 hybrid cuts without fallbacks
are identical to the 2026-10-14 runs. With `--peak-source max-scl` every piece falls back: frame
peaks equal `raw_max_pq` of a direct run, and the delivered RPU equals the piece max after the 2081
floor. On one cut 6 of 20 pieces came out lower (median 142, max 324 codes), on another 1 of 18
(16 codes). A v5 sidecar and a `histogram99` sidecar are re-analyzed. Mutants on the diff: 29
caught, 1 unviable, 0 missed. The corpus runs predate the review fix, which changes only the
analyzer `--help` and adds a check on the hybrid path.

Resolution: closes P9.2. A hybrid fallback piece now takes the peak of its own frames. Sidecar v6
adds `frames.max_pq_12bit` and `peak_source`. The self-check's one P2 (a pre-v6 analyzer refused
only after a full analysis) was fixed with the `--help` capability `l1-sidecar-frame-peak`;
Codex exec and the GitHub review found nothing. Accepted limits for the fallback peak: `--downscale 2`
and `--pre-denoise median3`. The 2026-10-14 decision that the fallback peak is the enclosing scene's
max is replaced.

### 2026-10-30: E18.2 Byte budgets in the contract (PR #82)

Step: - [E18.2][desk] Byte budgets in `.claude/workflow.md` "## Size limits" (`CLAUDE.md` 24,000,
  `AGENTS.md` 8,000, `ROADMAP.md` 68,000, owner 2026-10-30: 64,000 left about 560 bytes; ship
  plugin 1.6.0), and docs-keeper's budget line pointing at them. Gate: `size-check.sh --all` lists no bytes row. Needs: E18.1.

Gate evidence: on the PR head, `size-check.sh --all` lists no bytes row (`CLAUDE.md` 23,813,
`AGENTS.md` 2,353, `ROADMAP.md` 63,488 bytes), `--diff origin/main` prints nothing, and
`roadmap-ready.sh` gives no size warning with the ready hash unchanged (9dca7a7a0737). In a scratch
clone the hook notes a padded `CLAUDE.md` once and stays silent on the second stop.

Resolution: closes E18.2. The contract carries the three budgets under item E18, and docs-keeper's
rule points at it. The roadmap budget is 68,000, not the 64,000 the step first named (owner,
2026-10-30): 64,000 left about 560 bytes, the E18.1 dated pass found nothing more that could safely
move, and recent step PRs added 2-5 KB of new steps each. E18 stays in the roadmap because the
contract names it as the `item` of the budget bullets.

### 2026-10-29: E18.1 Trim the roadmap to open work (PR #81)

Step: - [E18.1][desk] Trim `ROADMAP.md` to open work: Status lines to the current state, finished-step
  notes, dated measurements and closed orders moved verbatim to the log. Gate: every removed line
  is in the log (links rewritten for `docs/`), the `roadmap-ready.sh` rows and `ready` hash
  unchanged, the `###` headings unchanged, and the file at or under 64,000 bytes.

Resolution: closes E18.1. `ROADMAP.md` went from 74,462 bytes on main to under 64,000; each
Status line gives the current state, and the old Status text, finished-step notes, dated
measurements and closed orders are under "Item history moved from ROADMAP.md on 2026-10-29"
below. The branch was rebased across PR #80; the WS6 and P8 Status lines take its answer.

Evidence: checked in the PR #81 session against main `6182649`. Every line removed from
`ROADMAP.md` is in this log, links rewritten for `docs/` (0 missing). The `roadmap-ready.sh` rows
and `ready` hash equal those of the trim's parent, the commit that adds E18; against main they
differ only by E18's own rows and the `### E18` heading (review finding F1, left to the owner).
The `###` headings are otherwise unchanged, and the file was 63,827 bytes before this close.

E18 Status before this close:
- **Status:** Open. Nothing landed; history in [the log](docs/ROADMAP_LOG.md) (2026-10-29).
  `ROADMAP.md` is 74 KB, read on every `/ship:roadmap-next` and `/ship` run. Open: E18.1, then
  E18.2.

### 2026-10-29: WS6.6 View the redesigned canary on the LG OLED C9 (PR #80)

Step: [WS6.6][owner] View the redesigned canary on the LG OLED C9. Gate: the item's gate (3): viewed
  on the LG OLED C9, answer recorded. Needs: WS6.5.

Resolution: closes WS6.6 and meets WS6 gate (3) for the C9: the LG OLED C9 evaluates the Profile
8.4 chroma composer at `code / 1023`, so the bt2100 fit stays and no refit follows. Viewed by the
owner on 2026-10-29 through Plex on the Nvidia Shield TV Pro, Dolby Vision Cinema, Dolby Vision
badge on all seven pages; section 0 by the owner's default ("same devices as all previous tests").

Evidence: `~/mkvdovi-work/ws6-canary-2026-10-29/` (local). `answers.json` holds the answers
verbatim; `score.txt` scores them by the pre-registered rules of `PREREG.md` v2. Every decisive
answer fell on the `code / 1023` side: P1 (911.5 against 912.5) six of six for each composer (RR5,
RR10, RRm10) and Q (911.25 against 912.25) two of two for each. The REF page read "same" on every
row; the texture catch read "same" on 4 of 6 pages and the dithered patch on 2 (the pre-registered
limit). The answers followed the code on mirrored pages (no side bias) and agreed at gain −10 (no
tint preference) and gain 5 (no shift growing with the gain at 912). They match libplacebo's
`code / 1023` answers row for row (`render/answers_libplacebo.json`). Q also separates
`code / 1023` from `(code + 0.5) / 1024`. Scope: one device and one picture mode; the neutral
shift near code 944 (WS6.4, WS6.9) is a device behaviour this result does not explain.

### 2026-10-29: WS6.5 Build the redesigned canary (PR #80)

Step: [WS6.5][desk] Build the redesigned canary around the neutral shift WS6.9 measures (WS6.4 found
  no slope limit) and within the coefficient range real RPUs use. Gate: a discriminating canary, a composer that is
  neutral under one normalization and visibly coloured under the other, checked in libplacebo and
  handed off for the C9 with a `VIEWING_GUIDE.txt`. Needs: WS6.9 (the WS6.4 outcome, 2026-10-21,
  showed a gain-dependent neutral shift larger than the normalization difference; if WS6.9
  answers the question on its own (gate (3)), WS6.5 and WS6.6 are dropped).

Resolution: closes WS6.5; WS6.6 viewed it the same day. A blind forced-choice canary at BL chroma
code 912, away from the shift near 944 (WS6.9). v1 (one gain-10 page per composer) was checked by
an Opus skeptic before any viewing and replaced: a leftover shift and a scale difference were not
separable at one gain, a tint preference was not controlled, the key had an error, and "same"
answers were trusted beyond the eye's resolution. v2: composers RR5, RR10 (gains 5 and 10,
constant −1.25) and RRm10 (gain −10, constant 1.125), all inside the real-RPU envelope (constant
[−1.253, 1.137], coefficients ±18), each on a page and its mirror, plus a gain-0 REF page; five
rows of touching patches per page (P1 three times with balanced sides, Q, and a flat-against-dither
texture catch); delivered as the Plex show "WS6 canary" with a guide that gives no hint of the
expected side.

Evidence: `~/mkvdovi-work/ws6-canary-2026-10-29/` (local). `design.txt`: every composer inside
the envelope, slope at U0 equal to its gain, neutral code 911.555 under `code / 1023`. `run.log`
and `build_checks.txt`: 7 of 7 pages decode to their planned frames, base layers identical, each
page's RPU differs from REF's only in the mapping. `render/check.txt`: libplacebo picks the
`code / 1023` side on every P1 and Q row, reads every T and REF row as equal, and puts the crossing
of each page at 911.555. `score.py` gives the pre-set decision for synthetic observers of each
hypothesis, flags a tint-preferring and an always-left observer, and returns "code/1023 holds" on
libplacebo's own answers.

### 2026-10-29: E13.11 Function-length lint and the size contract (PR #79)

Step: [E13.11][gpu] Function-length lint and the size contract: `too_many_lines = "warn"` in
  `Cargo.toml`, an `#[expect]` naming its step on each of the 10 functions over 150 code lines,
  `clippy.toml` cut to its live key (no `msrv`: clippy reads `dovi_rpu_builder`'s 1.88; the
  `tools/` crates set none and lint at the toolchain's MSRV),
  `## Size limits` in `.claude/workflow.md`, and the size note moved from `rust-check.sh` to the ship
  plugin's global hook. Gate: fmt, clippy (also `--features cuda`), tests; the L1 gate without
  `--update`; `scripts/cuda-parity.sh` (the markers sit in its paths); a 160-statement probe
  function fails clippy.

Resolution: closes E13.11. `clippy::too_many_lines` now fails the gate above 150 code lines. The
10 functions over it carry `#[expect(…, reason = "E13.<n>: split by phase")]` naming E13.6,
E13.8–E13.10 and the new E13.12–E13.17; E13.18–E13.21 hold the two `tools/` files over 800 lines
and the lint follow-ups. Without `msrv`, the `tools/` crates (no `rust-version`, default lint
levels) lint at the toolchain MSRV, so `manual_is_multiple_of` failed the `tool:fit_hlg_composer`
gate (found by the pre-PR panel); the three checks in `tools/fit_hlg_composer/src/siting.rs` use
`is_multiple_of` now. `tools/compare_baseline` already failed clippy on main
(`unnecessary_map_or`, `src/main.rs:56`); it is untouched here.

Evidence: on the CUDA host at the reviewed head, the repo gate (fmt, workspace clippy,
`scripts/ci/test-gate.sh`), `clippy-cuda`, the L1 regression gate without `--update` (5/5 cuts),
`scripts/cuda-parity.sh` PASS and the `tool:fit_hlg_composer` gate passed; a 161-line probe
function in `dovi_rpu_builder` failed clippy with "this function has too many lines (161/150)";
CI on PR #79. Cross-review: Codex (gpt-6.1-sol, high) exec and Codex's GitHub review LGTM; the
pre-PR panel's one finding (the `tools/` MSRV lint) fixed.

### 2026-10-28: WS6.8 Build the neutral-finder probe (PR #78)

Step: [WS6.8][desk] Build the neutral-finder probe (owner, 2026-10-22): composers neutral at the same
  BL chroma code u0 with gains about 1 (bt2100-like), 1.5, 2.5 and 5, each over a fine sweep of
  BL chroma codes covering the shift WS6.4 found (about 938–962), so the code where the C9 shows
  grey can be read per gain. If the owner's X-Rite i1Display Pro can be read from a script
  (ArgyllCMS `spotread -O`), the probe is a timed sequence of full-field codes per file, measured
  automatically; otherwise patch rows read by eye. Gate: the probe checked in libplacebo and handed
  off with a `VIEWING_GUIDE.txt` (plus the measurement script when metered).

Resolution: closes WS6.8; WS6.9 (the metered session on the C9) is next and needs the owner. The
probe is metered (owner decision 2026-10-27): ArgyllCMS 3.5.0 `spotread` reads the i1Display Pro
from this PC, picture mode Dolby Vision Cinema, 15 runs in about 40 minutes. 13 files: a gain-0
reference (played at the start, middle and end), arm A centred at code 912 with gains 0.25, 0.5,
1, 1.5, 2.5, 5 and 10, arm B centred at code 160 with gains 0.25, 0.5, 1 and 2.5, and a control
whose composer ignores the BL chroma. Arm A sits at 912, not 944, so every sweep stays at or below
code 960. Holds play in a shuffled order inside each file and the files in a scrambled order. The
analysis compares ln(R/G) and ln(B/G) with the interpolated reference and fits neutral code
against gain; its outcome rules are pre-registered (`PREREG.md` draft 2; draft 1 was checked by an
Opus skeptic and Codex). Arm A intercepts at gain 0: 911.6 under `code / 1023`, 912.4 under
`code / 1024`, 912.2 under a 12-bit `4·code / 4095` tunnel. The method is in
[`PLAYBACK.md`](PLAYBACK.md) "Metered tests".

Evidence: `~/mkvdovi-work/ws6-neutral-probe-2026-10-27/` (local). `run.log:70`: the libplacebo
gate passed with outcome H1023, decision "code/1023 holds". `render/analysis.txt`: every Cb and Cr
crossing within 0.03 code of `code / 1023` (worst A10 Cb, 911.527 against 911.555) against the
0.1-code gate, arm intercepts 911.558 and 159.925 (expected 911.555 and 159.922). `selftest.txt`:
nine synthetic devices (each hypothesis, drift, a curved shift, a noisy slow meter, an output
offset) give their pre-set outcomes, none a false "code/1023 holds". `build_checks.txt`: each
file's extracted RPU is byte-identical to the written one, and the base layers match the built
ones. The measurement script is `probe_meter.py` (`check`, `run`, `analyze`). Hand-off: forplex
`WS6-neutral-probe-2026-10-27` (13 `.DV.mkv` files and `VIEWING_GUIDE.txt`), listed in
`TESTS_PENDING.txt`. Cross-review: Codex exec (gpt-6.1-sol, high) and Codex's GitHub review
LGTM; the pre-PR panel's two doc findings (the libplacebo tolerance, an unsourced luminance
ratio) were fixed before the review.

### 2026-10-23: E16.2 RPU builder input checks (PR #68)

Step: [E16.2][desk] Validate in `RpuBuilder::new`: refuse those values (and an empty or inverted 8.1
  source range) as `Error::OutOfRange`, with a backstop write of the base so a builder that exists
  writes every shot; add `Level6::clamped` for SEI values and `Error::code` for JNI; correct the
  three doc points. No delivered RPU, `extra.json` or mkvdovi output changes. Gate: unit tests at
  10001, 8192, 9 targets, L9 255, L11 16 and a 4096, empty and inverted source range fail on the
  parent and get `Error::OutOfRange` from `new`; values at the limits write; the fixture tests and
  the live `dovi_tool` test stay byte-identical; the repo gate and `tool:rpu_builder_check` pass.

Why: E16.1 shipped `dovi_rpu_builder` (#67). A review from the NuvioTV fork (its
  `ROADMAP_LOG.md`, 2026-10-23) found that `RpuBuilder::new`
  (`dovi_rpu_builder/src/builder.rs:93`) accepts parameters that every later `ShotRpu::write`
  refuses as the generic `Error::Rpu`: L6 above 10 000, L5 offsets above 8191, L9
  `source_primary_index` 255, L11 `content_type` above 15, more than 8 trim targets, an 8.1 source
  range above 4095. An empty or inverted 8.1 source range is written without complaint. The docs
  overstate `panic = "abort"` (it covers this workspace only), omit the L3 and L254 that every CM
  v4.0 RPU carries, and tell callers to reset the HDR10+ scene hold after a seek, which is the
  caller's policy.

Resolution: closes E16.2 and the item E16. `RpuBuilder::new` builds the L5, L6, L9 and L11 blocks
and runs the `dolby_vision` writer's own `validate` on each, counts trim targets by distinct PQ
code (the crate merges L2 blocks that share a `target_max_pq`, so 9 targets with 8 codes still
write; `MAX_TRIM_TARGETS` 8), refuses an 8.1 source range above 4095 or with min >= max, and
returns `Error::OutOfRange` for all of them. A backstop write of the base at the end of `new`
proves every later write, so `Error::Rpu` is now an internal failure only. On the parent the L2,
L5, L6, L9, L11 and 4096 cases passed `new` and failed at `write` with `Error::Rpu`; the empty and
inverted source ranges wrote without error, so refusing them is this crate's rule, not the
`dolby_vision` crate's (`source_range_81` never produces one). New API: `Error::code` (1 to 7; 7 is
`Rpu`), `Level6::clamped` and `Level6::MAX_VALUE`, `MAX_TRIM_TARGETS`. Docs
([`RPU_BUILDER.md`](RPU_BUILDER.md)): `panic = "abort"` covers this workspace only, an FFI caller
still uses `catch_unwind`; every CM v4.0 RPU, the static 8.4 one included, carries the neutral L3
and the L254 of `CmV40DmData::default_safe()`; `Hdr10PlusHold::reset` leaves seeks to the caller's
policy (the fork's default, mkvdovi parity, has no refresh mid-shot). No delivered RPU,
`extra.json` or mkvdovi output changed.

Evidence: `new_refuses_values_the_rpu_cannot_carry` (red on the parent) and
`values_at_the_limits_are_written` in `dovi_rpu_builder/src/builder.rs`,
`level6_clamped_caps_each_field_at_10000` and `codes_are_fixed`; the fixture tests and the live
`dovi_tool` 2.3.4 test unchanged and passing; the repo gate (fmt, workspace clippy,
`scripts/ci/test-gate.sh`) and `tool:rpu_builder_check` passed; `cargo check --target
aarch64-linux-android` passed; CI on PR #68. Cross-review: Codex (gpt-6.1-sol, high) and Gemini
(3.8 Flash) LGTM; the pre-PR panel confirmed nothing (one Fable P2 refuted).

### 2026-10-22: E16.1 In-process RPU builder library (PR #67)

Step: [E16.1][gpu][corpus] A new workspace crate with the RPU builders: one complete RPU NAL per access
  unit for 8.1 and 8.4 (composers preset, bt2100, canary), HDR10+ ST 2094-40 payload → L1, static
  8.1 and 8.4 (owner, 2026-10-22: static 8.4 L1 max 3079, average the pooled measured bt2100 scene
  average of the four HLG development cuts, `l1_avg_pq_cm_version` V29); `mkvdovi` takes its
  extra.json definition from the crate and still calls `dovi_tool generate`. Gate: `mkvdovi`
  extra.json and RPUs unchanged (`scripts/rpu-baseline.sh compare --require-identical-l1` and
  `sha256sum` of `RPU.bin` on the nine 0.7.0 baselines); the builder's output equals the `RPU.bin`
  records of `dovi_tool` 2.3.4 for every case (8.1 shots V29 and V40, 8.4 preset/bt2100/canary,
  static 8.1 and 8.4, HDR10+ for each peak source); `cargo check --target aarch64-linux-android`
  passes; unit tests for each builder.

Resolution: closes E16.1 and the item E16. A new workspace crate, `dovi_rpu_builder`
([`docs/RPU_BUILDER.md`](RPU_BUILDER.md)), builds one complete RPU NAL per access unit in-process,
byte-identical to `dovi_tool generate` 2.3.4. `mkvdovi` takes its `extra.json` from it
(`RpuParams::extra_json`) and still calls `dovi_tool generate`; no CLI flag, sidecar or delivered
RPU changed. The canary shift moved to `dovi84_composer::canary_mapping`, next to a new
`check_mapping_writable`. The fork's later DV7.3 rewrite entry point still needs E15.1 first.
Cross-review: Codex (gpt-6.1-sol, high) and Gemini (3.8 Flash) LGTM; the pre-PR panel found
nothing.

Why this item: the NuvioTV fork (`tinof/NuvioTV-Fork`, branch `perf/shield-pass`, `ROADMAP.md`
Appendix A, step DV2.1) adds an RPU to each access unit during playback on a Shield TV Pro 2019
and wraps this crate in a JNI staticlib (DV2.2; JNI stays in the fork). Its DV3.2 (HLG → 8.4
static) is gated by the P8 canary turning green through the app's own conversion, so the library
carries the canary. Not in this item: switching `mkvdovi` to in-process generation (an owner
decision tied to P10.3; [`HLG_COMPOSER.md`](HLG_COMPOSER.md) section 7 (c)).

Static 8.4 L1 (owner, 2026-10-22): min 0, avg 1283, max 3079, `l1_avg_pq_cm_version` V29. The
average is the frame-weighted mean of the measured scene averages of the four HLG development
cuts, from fresh `dovi84-bt2100-v1-spec420` runs (accurate sampling, CUDA). The g3 run was
identical to its 0.7.0 baseline sidecar. Scene peaks run from 2293 to 3079, 36 of 65 at 3079.

| Cut | Frames | Mean scene average (12-bit PQ) |
|---|---|---|
| Wimbledon 2024 final rally | 3051 | 874.9 |
| Glastonbury 2025 Supergrass stage | 1550 | 1511.9 |
| Green Planet tropical canopy | 1526 | 1377.1 |
| UCL Bayern–PSG match action | 3033 | 1528.2 |
| Pooled | 9160 | 1282.67, rounded to 1283 |

Evidence (WSL2 RTX 4070 host; `~/mkvdovi-work/e16-1-2026-10-22/EVIDENCE.md`):

- **`mkvdovi` unchanged.** `scripts/rpu-baseline.sh compare --require-identical-l1` against
  `~/mkvdovi-work/rpu-baseline/0.7.0`:
  - cases: default d1, g3, h1, r1, r2, r4; `--mdfix` r4, r5; `--hlg-composer preset` g3
  - all nine pass, every `RPU.bin` sha256-identical, and `mkvdovi`'s own log lines identical
    after normalization
  - captures in `~/mkvdovi-work/rpu-baseline/e16-1-0e07f62/`
  - the byte-exact `extra.json` goldens pass, plus new HDR10+ (V40, no sidecar) and CM v2.9
    goldens captured from main@67632bc before the move
- **Builders = `dovi_tool` 2.3.4**, checked four ways:
  - committed fixtures (`dovi_rpu_builder/tests/fixtures`, from `make_fixtures.sh`; bt2100 and
    canary through `fit_hlg_composer`)
  - the cases: 8.1 with shots (V40 with the V29 floor, V40 with the V40 floor, V29), 8.4 preset,
    bt2100 and canary, static 8.1, static 8.4 bt2100 and canary, and two synthetic HDR10+
    sequences for every peak source under V29 and V40
  - a live `dovi_tool` test (runs in the test gate; CI installs the pinned 2.3.4)
  - a serde-path equivalence over 96 parameter combinations (`tools/rpu_builder_check`)
- **HDR10+ real content.** The eight HDR10+ development cuts × 4 peak sources × V29/V40, the
  stream's own SEI payloads ordered as `hdr10plus_tool` 1.7.2 orders them:
  - 64/64 runs byte-identical over 11,841 frames
  - parsed values equal to the JSON for every frame and peak source
  - scene starts equal to `SceneInfoSummary` on every run
- **Android.** `cargo check --target aarch64-linux-android -p dovi_rpu_builder` passes (new CI job
  `rpu-builder`). No NDK on the host, so no cargo-ndk build (the fork's DV2.2).
- **Unit tests for each builder.** They cover both sides of the clamps, the composer and
  block-level guards, the HDR10+ identity fields, malformed and multi-window payloads, every
  `SceneKey` field and the scene-refresh flag. Two deliberate mutations of the builder turned the
  fixture tests red.
- **Gates on the final code:**
  - the gate (only allowed skips), clippy-cuda, `scripts/cuda-parity.sh` PASS, the L1 gate
    without `--update`
  - `tool:fit_hlg_composer`, `tool:rpu_builder_check`
  - `cargo deny` (Android target added to its graph), `cargo audit`, `release-version-check v0.7.0`

Found on the way: `hdr10plus/json` and `dolby_vision/serde` turn on `serde_json/preserve_order`,
so they live only in the excluded tool. Raising `clippy.toml` msrv to 1.88 turned on new lints in
`fit_hlg_composer`, so it stays at 1.82. `tools/compare_baseline` fails clippy under the current
toolchain on main too (pre-existing).

### 2026-10-21: WS6.4 View the slope ladder on the LG OLED C9 (PR #66)

Step: [WS6.4][owner] View the slope ladder on the LG OLED C9. Gate: the steepest chroma slope the C9
still follows recorded in the log. Needs: WS6.3.

Resolution: closed by owner decision (2026-10-22). Gate answer: the C9 follows the curve's shape at
every slope tested, up to 20.46; the pre-registered g\* is undefined (outcome "anything else")
because the neutral moves with the gain. Follow-up: WS6.8/WS6.9.

Viewed by the owner, who sent one photo per file (kept locally); Claude read each photo in the
guide's terms and the owner confirmed the reading by eye. The confirmed readings are the RESULT
block of the work directory's `VIEWING_GUIDE.txt`; the earlier `owner-report.txt` holds the
2026-10-19 in-person answers for WS6L_1 and unconfirmed drafts for WS6L_2/WS6L_3. Section 0:
Plex on the Nvidia Shield TV Pro, picture mode Dolby Vision Cinema (owner, 2026-10-22). That
differs from Dolby Vision Cinema Home, the mode announced for the 2026-10-19 in-person session
and used for the 2026-10-17 canaries. Not recorded for the photos: TV firmware, Shield software
version, HDMI input, room light (2026-10-19: Shield → C9, dim). Dolby Vision badge on all eight
files.

| File | Rung | Background | Row 1 | Row 2 | Row 3 | Class |
|---|---|---|---|---|---|---|
| WS6L_4 | H2.5 (g 2.5) | dark | (not counted) changes, 5/6 | changes, 5 | changes, 4/5 | O |
| WS6L_5 | HT (g 5) | dark | changes, 7 | changes, 6/7 | changes, 5 | O |
| WS6L_2 | H5 (g 5) | dark | changes, 7 | changes, 7 near grey | changes, 5/6 | O |
| WS6L_7 | H10 (g 10) | dark green | changes, all green, 7 | changes, 7 | changes, 7, none grey | O |
| WS6L_1 | HK10 (g 10, constant −9.28) | faint green | changes, all green, 7 | changes, 7 | changes, 7, none grey | O |
| WS6L_6 | H20 (g 20.46) | clearly green | changes slightly, all green, 7 | changes, 7 | changes, 7, none grey | O |
| WS6L_3 | HA (g 20.46, old structure) | clearly green | almost the same, green | changes slightly, 7 | changes, 7, none grey | X/O |
| control | bt2100 | purple | purple | purple | purple | as predicted |

(Patch numbers are "closest to grey"; row 1 is 941–947 in 1-code steps, row 2 938–950 in
2-code steps, row 3 932–956 in 4-code steps; patch 4 = 944 everywhere. WS6L_1's background:
black in the owner's in-person report of 2026-10-19 (Cinema Home), faint green in the
confirmed photo reading of 2026-10-21 (Cinema); the rows agree.)

**Outcome under the pre-registered table: "anything else".** No H rung passes (H2.5 is O on
row 2), so g\* is not defined, and none of the A, B, C rows fits (no flat or kinked H rung).
By the guide, WS6.5 gets no verdict from this test, and a follow-up probe comes first.

**What the viewing does show:**
- **The C9 follows the curve's shape at every slope up to 20.46.** Every counted row grades
  monotonically from green to the high-code end; nothing is flat or clamped. The 2026-10-17
  "uniform green" was not a slope limit (that viewing was in Cinema Home, this one in Cinema).
- **The neutral point moves to higher BL chroma codes, more for steeper curves.** The
  apparent neutral is about 946 for H2.5 (model 943.5 under /1023, 944.5 under /1024), about
  948.5 for HT and 950 for H5, and above 956 (beyond the last patch) for H10, HK10, H20 and HA.
  In composed chroma that is about 0.006 below the model at g 2.5, 0.024–0.032 at g 5 and more
  than 0.12 at g 10 (more than 0.25 at g 20.46). Code shifts this size are 3 to 14 times the
  0.92-code `code / 1023` vs `code / 1024` difference.
- **The shift follows the gain, not the coefficients.** HT (gain 5, a term of 7.7) matches H5
  (gain 5, terms below 1); HK10 (constant −9.28) matches H10 (constant −1.25); HA matches
  H20. So the out-of-range constant and large terms were not the 2026-10-17 problem.
- **No input transform explains it.** Every rung is neutral at the same u0, so any change of
  how the TV reads the BL chroma code (another normalization, an offset, a clamp, coarser
  quantization) would move all rungs' neutral to the same code. A constant offset of the
  composed chroma would move it less for steeper rungs. The observed shift grows with gain.
- **All three pre-registered device models are out.** The ±8 running sum, and the
  stored-chroma clamps at 940 and 948 each predicted a different pattern (C, B, A); none
  appears. This rests on the ladder rows alone. The 2026-10-17 canaries' surround, which all
  three predicted green, is unresolved: answered green from memory on 2026-10-19
  (`owner-report.txt`), later recalled as black, and the owner is not sure (2026-10-22). The
  ladder's steep files do show a green surround (code 944 at black luma), consistent with the
  shift.

Not covered: why the neutral moves (the C9's composer arithmetic, or its display management
acting on these curves), and whether the shift extrapolates to the production bt2100 composer
(gain about 0.7–1.1; at the observed rate the shift would be under about one code). The
`code / 1023` question stays open: a slope canary needs the shift to be known first, since it
exceeds the normalization difference at every gain tested.

Photos: `docs/in/` in the working tree (not committed); hand-off folder
`WS6-slope-ladder-2026-10-18/`; work directory `~/mkvdovi-work/ws6-slope-ladder-2026-10-18/`.

### 2026-10-18: WS6.3 Build the slope ladder (PR #66)

Step: [WS6.3][desk] Build the slope ladder. Gate: the ladder checked in libplacebo and handed off for
the C9 with a `VIEWING_GUIDE.txt`.

Resolution: gate met. libplacebo v7.374.0 within 0.54 12-bit codes of the model on every decisive
patch (`render/compare.txt`); handed off in forplex `WS6-slope-ladder-2026-10-18/` with
`VIEWING_GUIDE.txt`.

The 2026-10-17 canary gave no verdict. Its chroma composer had a slope of 20.46 times identity
(0.02 per BL code) and a constant of −9.28, and the C9 showed it as one flat green. Composers the
C9 is known to follow have constants between −1.25 and +1.14 (bt2100, the preset). The ladder
measures how steep a chroma curve the C9 still follows. Three probes separate the slope from
term size and from the out-of-range constant. Design: a judge panel of three Opus designers
(least effort, separating the causes, working back from WS6.5), the owner's choice of 8 files,
and two Codex plan reviews.

**Composers.** All keep the bt2100 luma curve. Cb = c + a1·u + a2·u² + a3·u³, with Cr the same
on v and no luma or cross terms. Each is neutral at u0 = 944·(1/1023 + 1/1024)/2, so patch 4
sits 0.46 code from grey under both normalizations and the ladder does not answer WS6.5's
question. Gain g is dCb/du at u0.

| Rung | g | Constant | Coefficients u, u², u³ | Largest term at u0 |
|---|---|---|---|---|
| H2.5 | 2.5 | −1.25 | 1.064, 1.154, −0.271 | 0.98 |
| H5 | 5 | −1.25 | −0.171, 1.121, 1.216 | 0.95 |
| H10 | 10 | −1.25 | −3.103, 2.057, 3.647 | 2.86 |
| H20 | 20.46 | −1.25 | −8.333, 2.057, 9.795 | 7.69 |
| HT | 5 | 0 | −5.853, 9.034, −2.277 | 7.69 (H20's) |
| HK10 | 10 | −9.2807 (the old constant) | 7.271, 7.883, −4.629 | 6.71 |
| HA | 20.46 | −9.1964 | k = 3.791 on all three (the old structure) | 3.50 |

All coefficients lie inside the preset's range [−18.26, 18.76]. The H constants are the
preset's own −1.25.

**Pattern.** One HLG page (x265 lossless, level 5.1, 750 frames). Three rows at BL luma 640
(117 nits grey through bt2100) hold seven patches each, around Cb = Cr = 944, spaced 1, 2 and 4
codes. The background is (64, 944, 944) and there is no centre marker.

The plan had rows at luma 600/680/760 with 4-code spacing. Its own design check failed: the
central patches of H10, H20 and HA fell outside the C9's range, which is ≤ 600 nits and P3. A
row therefore counts for a rung only when patches 3–5 stay inside that range and the
neighbouring steps are ≥ 8 ΔE_ITP. Steep rungs are read on the fine rows, shallow rungs on the
coarse rows.

Patch 4's tint is 2 / 4.5 / 9 / 18 ΔE_ITP from H2.5 to H20. On the 1-code row, patch 3 or 5 is
almost as grey as patch 4, and which one depends on the normalization, so that row accepts any
of 3–5.

**Counterfactual decodes.** Before viewing, the tool decoded the 2026-10-17 canaries and the
ladder under these models:
- order-3 terms dropped;
- coefficient clamps at 2, 4 and 8;
- a ±8 saturating accumulator, terms first or constant first;
- constant clamps at 2 and 4;
- a [0.4, 0.6] output clamp;
- stored-chroma clamps at 940 and 948;
- 17- and 33-node 3-D LUTs.

Three models reproduce the 2026-10-17 patch colours (both canaries uniform green, control
purple): the terms-first ±8 accumulator, and the clamps at 940 and 948. Each predicts a
different ladder vector, so none collide, and each has its own row in the guide's
pre-registered table. All three also predict a green background for the 2026-10-17 canaries,
which that test did not ask about.

**Checks (all passed):**
- **Design:** f(u0) = 0.5 to 2^−24, slope within 0.1%. Patch 4 is greyest on every reading row
  under /1023 float, /1024 spec fixed point and (c+0.5)/1024. Spec composed chroma never clips.
  The background stays ≤ 0.05 nits.
- **Files:** every frame of each extracted RPU carries its composer and none of the other seven.
  Each extracted RPU equals the written one byte for byte. Between rungs only the mapping
  differs. Against the control only the mapping, L1 `avg_pq` (3071 → 2291) and the CRC
  differ. The shared L1 is H20's, measured 62/2291/3079 and written 12/2291/3079 after the
  generator's min clamp; the control's measured min (2214) is clamped to 12 too (`run.log`).
- **Decode:** the base layers of all 8 files are `cmp`-identical, and 750/750 decoded frames
  equal the page.
- **libplacebo v7.374.0** (pinned settings): within 0.54 12-bit codes of the model on every
  decisive patch, and patch 4 is the greyest rendered patch on every reading row.
  - The 1-code tolerance was gated on the decisive patches, not on every patch in [0.02, 0.98]
    as planned. Saturated outer patches with a channel near black differ by up to 53 codes, and
    are identical under `gamut_mode=clip` and `warn`. Clipped patches differ by up to about
    1460 on the rungs and 1833 on the control. Those patches get a hue-order check. The
    bt2100 control has no patch inside the display range, so it got only the hue-order check
    (`render/compare.txt`).

**Viewing guide.** It records the section 0 fields, plays the control last and stops playback
between files. Report form per file: plays, DV badge, background, then for each row changes /
same / partly and the patch closest to grey. The key and the table follow the answers. g* is
the steepest of H2.5–H20 that passes together with every shallower one. It is nominal: WS6.5
checks the gain itself. An Opus reviewer checked the guide against the tool output twice before
the hand-off.

Files: forplex `WS6-slope-ladder-2026-10-18/` (`WS6L_1`…`WS6L_7`, `WS6L_control`,
`VIEWING_GUIDE.txt`, `reference-renders/`). Work directory, `run.sh` (rebuilds the set),
`versions.txt` (mkvdovi and hdr_analyzer_mvp 0.7.0 +cuda, dovi_tool 2.3.4) and the
`ws6ladder` evidence crate: `~/mkvdovi-work/ws6-slope-ladder-2026-10-18/`. Next: WS6.4, the
owner's viewing.

### 2026-10-18: v0.7.0 released

Release PR #63 (squash a65dcd9) set every shipped crate, README and CITATION to 0.7.0 and dated
the CHANGELOG section. The section adds an upgrade note for `--cm-version v29` users. Contents: P7
(#49), P9 opt-in flag (#50), P11 (#52) and P13 (#53). There was no rc, because nothing needed a
test outside CI (owner decision 2026-10-14). P12.1 was not merged and moves to the next patch.

Before the tag, on a65dcd9 (`mkvdovi 0.7.0`, `hdr_analyzer_mvp 0.7.0 (+cuda)`):

- The `release.yml` dry run (run 39118006758) passed on all five targets. `scripts/release-check.sh
  v0.7.0` passed.
- `scripts/cuda-parity.sh`: PASS.
- Nine fresh RPU captures (six default, two `--mdfix`, one `--hlg-composer preset`) against
  `~/mkvdovi-work/rpu-baseline/0.6.0/`: `compare --require-identical-l1` exit 0 and `RPU.bin`
  byte-identical on all nine. mkvdovi's own log lines are identical, with versions normalized,
  except for the P11 notice lines in the two `--mdfix` logs. Script and logs:
  `~/mkvdovi-work/rpu-baseline/0.7.0/` (these captures are also the 0.7.0 baselines).

The tag run published v0.7.0 as the latest release. P9.3 and E12.1 (v0.8.0) can start now.

### 2026-10-17: C9 viewings, WS6 canary and P10 `ms_weight`

Viewed by the owner the same day. Path: Plex on the Nvidia Shield TV Pro into the LG OLED C9,
picture mode Dolby Vision Cinema Home. Not recorded: TV firmware, Shield software version, room
light. Answers are given as reported, before the interpretation or the key were shown.

**WS6 (3), `WS6-normalization-2026-10-17`:** Dolby Vision on all three files. WS6_1 and WS6_2:
"no grey patch", "all green", the same green on all seven patches. WS6_3 (control): strong
pink/purple, as predicted. This falls under the guide's "anything else" row (no conclusion); its "no grey patch at all,
all patches strong purple" row does not match either, since the canaries differed from the
purple control. Under `code / 1023`,
`code / 1024` and `(code + 0.5) / 1024` alike, the model predicts a green-to-magenta row with one
or two near-grey patches (ΔE_ITP 0 to about 130 across the row, `design.txt`). The TV applies
these RPUs (they differ from the control) but does not follow the steep chroma curve: the
composed chroma comes out flat and low. A plausible reading, not tested: the C9 clamps either
large MMR coefficients or the composed chroma, and a clamp to the bottom of the range renders
green. That reading would also fit the P8 green canary, but P8's subtle evidence (the preset's
visible tint against a neutral bt2100) still shows that composers in the normal coefficient range
are applied. No verdict on `code / 1023`. Next: a slope ladder (rows of increasing chroma slope,
from bt2100's magnitude upward) to find where the C9 stops following the curve, then a canary
inside that range, with more patches if the step gets smaller.

**P10 step 4, `P10-ms-weight-2026-10-17`:** Dolby Vision on all four files; "no difference" on
both cuts. Key, opened after the report: storm-X = 2048, storm-Y = 512, firechase-X = 512,
firechase-Y = 2048. By the rule set before the test, generated L2 keeps `ms_weight` 2048 and the
step closes.

### 2026-10-17: P9 holdout scoring, P6 check list, WS6 and P10 hand-offs

**P9 step 1, holdout scoring** (evidence `~/mkvdovi-work/p9-holdout-2026-10-17/`; mkvdovi and
hdr_analyzer_mvp 0.6.0 +cuda, dovi_tool 2.3.4). The one scoring of `q-alita-01/02` and
`q-the-shining-01/02`, under the rule written before it; Alien and Deadloch were not opened. Retail
L1 from each cut's RPU (the parser reproduces the four development `embedded_l1.csv` files byte for
byte); a DV-free remux keeping HDR10+; two conversions each through `scripts/rpu-baseline.sh
capture` (`--analysis-quality accurate --hwaccel cuda`, the second with `--hdr10plus-l1 hybrid`),
all eight `--verify` passed; scored with a copy of the development `score.py` extended with max and
min MAE (it reproduces the development 37.58 / 18.91 / 338.43). Delivered RPU values (after the
generator's clamps) against retail per frame:

| Pooled, today → hybrid | MAE | Clause |
|---|---|---|
| Average, frames above the floor (4,095) | 276.58 → 33.83 | PASS |
| Average, all frames (5,806) | 315.90 → 25.24 | PASS |
| L1 max | 105.58 → 105.58 | PASS (equal by construction) |
| L1 min | 5.98 → 4.91 | PASS |

Per cut (average above the floor / all / max / min): alita-01 236.08 → 33.34 / 236.08 → 33.34 /
27.98 = / 0.00 → 10.86; alita-02 425.73 → 67.11 / 413.57 → 15.24 / 108.32 = / 0.00 → 8.72;
the-shining-01 291.33 → 17.43 / 291.33 → 17.43 / 246.54 = / 12.00 → 0.00; the-shining-02
262.69 → 49.32 / 321.88 → 35.02 / 39.77 = / 12.00 → 0.00. Hybrid: 15, 25, 12 and 14 pieces, 0
fallbacks, 0 mismatches against the hybrid rule. Caveats: the minimum splits by title (retail
writes 0 on every Alita frame, 12 on every Shining frame; libplacebo ignores L1 min); the max
clause cannot fail, since both paths take the HDR10+ peak; two titles, four one-minute cuts. Owner
decision: the default flips in the minor after v0.7.0.

**P6 step 1, check list** (evidence `~/mkvdovi-work/p6-checks-2026-10-17/list.md`, survey of the 45
development cuts, read-only). Every check warns only, so RPU baselines stay byte-identical. Owner
pick: C5, C1, C4, C7, C3.

| Check | Threshold | Development corpus |
|---|---|---|
| **C1** measured MaxCLL above the stated MaxCLL (`light_level`, `sample_rate` and `downscale` 1) | > 1.25 × | 6 of 25 cuts with a stated MaxCLL (The Shining mountain road 2.53×, Joker 972 / 676); Fury Road 1.01× is the negative |
| C2 stated MaxCLL above the mastering peak | > 1.10 × | 7 retail cuts (Fury Road, Saving Private Ryan); not picked, warns on correct discs |
| **C3** stated MaxFALL above MaxCLL (silent today: `resolve_light_levels` returns early) | any | none; needs a synthetic mux |
| **C4** HDR10+ peak or sampled RPU L1 max above MaxCLL | > 1.25 × | The Shining mountain road (MaxScl 3710 / 1633); the RPU form sees only the sampled windows |
| **C5** source RPU L6 against the container (decides the `--mdfix` output; pairs with P12) | MDL any, CLL/FALL > 2 % | Joker (RPU 992 / 285, container 676 / 87); First Man and Saving Private Ryan disagree too but are FEL |
| C6 RPU source range against its own L6 | > 2 codes | The Revenant only; no spec found that requires equality |
| **C7** HDR10+ MaxScl 0 on every frame (L1 max at the 100-nit floor under `max-scl*`, expected, not run) | all frames | Alien ×2, Alita ×2 |
| C8 HDR10+ frame count against the video, outside hybrid | any | none; needs a packet count (MediaInfo `FrameCount` is stale on 16 of 45 cuts) |
| C9 mastering primaries matching no standard set (label fallback picks BT.2020 silently) | > 0.002 | none |
| C10 container static metadata against the stream SEI | > 1 % | none |

Observation, not a check: in all nine HDR10+ JSONs the `DistributionValues` are not a monotonic
percentile list (one entry looks like a percentage). The `histogram` peak source takes their
maximum; whether that reads what it intends is not checked against ST 2094-40.

**WS6 (3), the `code / 1023` canary** (evidence `~/mkvdovi-work/ws6-normalization-2026-10-17/`).
Feasible: the chroma coefficient range (−65536 to 65535) lets a steep chroma composer (3.73 on u,
u², u³ and v, v², v³; constant about −9.3; bt2100 luma) turn the 0.93-code difference between the
conventions at BL chroma 956 into one patch step of ΔE_ITP 39–40. Pattern: three rows (about 90,
150 and 270 nits) of seven patches at BL chroma 953–959. WS6_1 is neutral under `code / 1024`,
WS6_2 under `code / 1023`, WS6_3 is the normal bt2100 control. Under `/1023` WS6_1 is grey at
patch 3 and WS6_2 at patch 4; under `/1024` at patches 4 and 5; a `(code + 0.5) / 1024` device
shows two equally near-grey patches. Lossless base layer, every decoded frame equal to the source,
identical base layers, RPUs checked per frame. libplacebo (`/1023`) matches the prediction within
0.47 of a 12-bit code with `upscaler=bilinear`; its default chroma upscaler moves the canary by
about half a code, so the test measures the device's effective chroma offset at the composer
input. Untested: lossless decode on the C9 (the guide has a "does not play" outcome).

**P10 step 4, `ms_weight` A/B** (evidence `~/mkvdovi-work/p10-ms-weight-2026-10-17/`, key in
`KEY.txt` there only). Two Fury Road cuts (4000-nit master, peaks above 800 nits); the 512 files
are rebuilt from mkvdovi's own `extra.json` with only `ms_weight` changed. A field diff of every
frame shows only the three `Level2.ms_weight` values and the CRC; base layers byte-identical. 2048
is the `dolby_vision` crate's zero point (`round(t·2048 + 2048)`), not documented as neutral for a
device. Retail RPUs in the development corpus carry 512 (First Man, Saving Private Ryan, The
Shining), 0 (Top Gun: Maverick, Alita, Skyfall) and 2048 (House of the Dragon, Joker, Inside Out 2).

**WS6 (2):** the procedure is [`PLAYBACK.md`](PLAYBACK.md), from how P8 ran and what it did
not record. After the C9 viewings the same day, at the owner's request, Claude corrected it: the
WS6 and P10 paths and picture mode, where to find the C9 firmware, lossless streams play through
the Shield, stay inside the coefficient range the device follows, an interpretation row for every
observation, how Claude asks the report questions, and finished test folders deleted only on
request (the WS6, P10 and P8 folders were deleted 2026-10-17).

### 2026-10-17: owner decisions on the waiting list and the missing gates

No code change. The owner settled every "Waiting for the owner" entry and stated a gate for
every `TODO(owner)` step; the gates themselves are in the `ROADMAP.md` items.

- **P9 holdout scoring:** score the four holdout cuts that carry retail DV L1 (`q-alita-01/02`,
  `q-the-shining-01/02`); Alien and Deadloch stay unseen (scoring them would need `cm_analyze`).
  The rule is written before any scoring: hybrid becomes the default if the average's pooled
  clamped MAE (above the floor and over all frames) is lower than today's HDR10+ path and the
  per-frame MAE of L1 max and L1 min against retail is not higher; the owner confirms the flip.
- **P13:** v29 RPUs stay without L2. A display treats a missing L2 for its target like a neutral
  trim, and v29 output never carried L2. P13 has no follow-up left and leaves the roadmap; its fix
  is in `CHANGELOG.md` `[Unreleased]`.
- **E14 step 2:** a separate test author is dropped as a rule; in-session tests plus the step 6
  `cargo mutants --in-diff` gate stay.
- **P8 step 1:** no second Dolby Vision device is available. The LG OLED C9 result stands alone;
  1.0.0 needs the WS6 `code / 1023` answer instead.
- **WS6:** Claude builds a discriminating canary (neutral under one normalization, visibly
  coloured under the other), checks it in libplacebo and hands A/B files to the owner for the C9;
  Claude drafts the written playback procedure for the owner to correct.
- **E12:** the Windows zip bundles the NVRTC DLLs, because the driver ships none and the
  analyzer compiles `kernels.cu` at runtime. The rc test runs on the Windows side of the RTX 4070
  dev host through WSL interop, with the CUDA toolkits (12.4 to 13.1 installed there) hidden from
  `PATH`, so it stands in for a driver-only user host.
- **P10 step 3:** decided by the WS7 simulator, not by a playback test.
- **E1 (2):** a self-hosted runner on the WSL2 host, for trusted runs only (no fork PRs).
- **E7 (2):** an always-on RPU frame-count check; full `--verify` stays opt-in.
- **E6:** tool versions go into a global MKV tag on the output.
- **P6:** Claude drafts a list of concrete source checks; the owner picks.
- **WS1:** a new peak estimator must beat `max` on pooled per-shot MAE against retail on the
  development tier, lose no frozen synthetic case by more than 1 code, match on CPU and CUDA, and
  hold on unseen holdout cuts.
- **Deferred items** got reopen conditions instead of gates: P4 (WS7 shows a gain), WS5 (R2),
  E5 (a user request), FEL (the owner lifts the hold), WS2 step 3 (something reads L4).

### 2026-10-17: E13 step 5, analyzer split

Pure move in `hdr_analyzer_mvp`; no behaviour change. Hook line counts (`.claude/hooks/rust-check.sh`)
before → after: `pipeline.rs` 1348 → `pipeline/mod.rs` 338, `analyze.rs` 629, `crop_space.rs` 162,
`scenes.rs` 252; `analysis/frame.rs` 1026 → `frame/mod.rs` 643, `peak.rs` 397; `analysis/gpu.rs` 951
→ `gpu/mod.rs` 224, `backend.rs` 728. Test modules keep their names as files.

- Proof (`~/mkvdovi-work/rpu-baseline/e13-step5/proof/`): `split.py` and `verify_move.py` from step 3,
  extended with `unwrap` ranges (an inline `mod x { }` moved to a file, body dedented by exactly four
  spaces) and `import_only` files (only `use` lines added). Each of the six move commits prints
  PURE MOVE OK against its parent; the fmt commit is reproduced by `cargo fmt --all` at its parent.
  Allowed edits: 23 `pub(super)` widenings, `include_str!("../kernels.cu")`, the rewritten import
  block of `pipeline/mod.rs`, one `use` line in four test files.
- `cargo test -p hdr_analyzer_mvp -- --list`: the same 125 names before and after.
- `proof/run-proofs.sh` reruns every proof in clean worktrees (`E13 STEP 5 PROOF OK`).
  `git diff --color-moved=plain --color-moved-ws=allow-indentation-change 9d33d85 28d341e`: the only
  non-moved lines are `mod` lines, imports, the widenings, the `include_str!` path and two rustfmt
  re-wraps (`CudaContext::new(0)` in `backend.rs`, one `kernel_composed` call in `gpu/tests.rs`).
- Gates on 28d341e: fmt, clippy, clippy `--features cuda`, `cargo test --workspace` CI-style
  (`--nocapture`, 429 passed, only the 7 allowed `Skipping` lines), `scripts/ci/l1-regression-gate.sh`
  without `--update`, `scripts/cuda-parity.sh` PASS.
- Optimizer on (both gates pass `--disable-optimizer`): release CPU and `+cuda` builds of main@941489d
  and 28d341e, analyzer defaults, on the synthetic PQ and HLG gate clips, d1 HOTD, g3 Green Planet
  (bt2100 and preset) and r1 Joker; every CUDA run `analysis.gpu: true`. All 12 `.bin` and `.l1.json`
  pairs byte-identical (`proof/evidence.sh`, `premove/`, `postmove/`).

### 2026-10-15: E14 steps 1 to 5, high-risk survivors covered

Test-only; no production code changes. E14 stays open.

- Step 1 (#54, 0c68d2a): PR CI installs the tool-dependent test tools. CI run 38753171952
  `Test (Ubuntu)`: synthetic_accuracy 10.51 s, hlg_profile84 5.99 s, open_gop_start 3.24 s,
  hdr10plus_hybrid 7.36 s; only allowed skips.
- Step 2 (P13 pilot): Codex wrote the P13 acceptance tests in 148 s; 3 were red on main. They found
  nothing an in-session test missed, and missed the pipeline wiring. Owner decision open: does a
  separate test author become mandatory?
- Steps 3 and 4: `cargo-mutants` on main@c74effb for `verify.rs` and the riskiest modules (owner
  choice), not the full step-3 list. 336 survivors: dovi84_composer 11, `verify.rs` 20, verifier
  142, pipeline (`deliver.rs`, `measure.rs`, `dovi_steps.rs`) 42, metadata 30, `rpu_check.rs` 91.
  Triage: 0 actual bugs, 120 print-only or equivalent, 215 missing tests, 19 high-risk groups.
- Step 5, first PR (`test/e14-high-risk`): tests for the 19 high-risk groups. `mappings_equal` and
  `check_header` in dovi84_composer; `--verify` frame-count, HLG sidecar and compatibility-ID checks
  on real muxed outputs; sidecar identity and luminance mapping, RPU profile classification and HLG
  transfer probes in metadata and `rpu_check.rs`; pipeline delivery steps (`extract_base_layer`
  bsf decision, `mux_output` resume predicate, `run_dovi_video_step`) against PATH-shimmed fake
  tools in `pipeline/tests.rs`. The shims live in one hash-keyed directory next to the test binary
  (`target/<profile>/deps/mkvdovi-shims-<hash>`), written by staged write and rename. The
  `verify.rs` sibling-analyzer helper skips a stale analyzer whose `--help` lacks a
  `Composer::ALL` luminance mapping name.
- After counts, 7 targeted runs at the branch's tests: composer 46 caught; pipeline dovi_steps 30;
  pipeline deliver 12; verify 11; classify-format 6 caught, 1 unviable; classify-rpu 2 caught, 1
  unviable; classify-sidecar 2 caught. All 0 missed, 0 timeout.
- Gates on e8658ee: fmt, clippy, clippy-cuda, test (429 passed, no unexpected `Skipping` lines),
  l1-regression (check mode), cuda-parity: all pass.
- Evidence: `~/mkvdovi-work/test-audit-2026-10-15/` (`triage.md`, `triage.json`, `mutants/`,
  `mutants-after/SUMMARY.txt`).
- Open: the medium- and low-risk groups, and the step-3 modules not yet run.

### 2026-10-15: P13, `--cm-version v29` writes a CM v2.9 RPU

Closes P13. Changes delivered output only under `--cm-version v29`.

- Before: `generate_extra_json` wrote `cm_version` only for v40, and `dovi_tool generate` defaults
  to V40. v29 output was CM v4.0 with the generator's L3, L9 (DCI-P3), L11 (cinema) and L254 and no
  L2; `--verify` passed no expected CM version for v29.
- Code: the v29 branch of `generate_extra_json` writes `"cm_version": "V29"`
  (`mkvdovi/src/metadata/rpu_config.rs`). `pipeline::expected_cm_version` passes the requested
  version to `--verify` for both values; `verify::assert_rpu_invariants` fails CM v4.0 metadata on
  frame 0 under V29 and a missing CM v4.0 block under V40. The `--mdfix` notice
  (`pipeline/mdfix_notice.rs`) no longer names generator-default L9/L11/L254 under v29; it names
  L3, L9, L11 and L254 as dropped ("a CM v2.9 RPU has no CM v4.0 levels"). The `V29_GENERATED_*`
  constants are gone.
- v29 output: r2 HDR10, g3 HLG (bt2100 composer) and the r4 MEL `--mdfix` rebuild report "DM
  version: 1 (CM v2.9)" in `dovi_tool info --summary`, carry no CM v4.0 data (cmv29 blocks L1, L5,
  L6; no L2) and pass `--verify`.
- CM v4.0 unchanged: the default d1 RPU and the r4/r5 `--mdfix` RPUs are identical to the 0.6.0
  baselines (`scripts/rpu-baseline.sh compare --require-identical-l1`).
- Resume: a 0.6.0 v29 temp dir regenerates its RPU, because `config::withdraw_stale_rpu` sees the
  changed `extra.json`.
- Tests: `extra_json_names_the_requested_cm_version` (hermetic). The `cm_version_acceptance_*`
  tests in `metadata/tests.rs` and `verify.rs` were written by Codex from a behaviour-only spec (the
  E14 pilot, `~/mkvdovi-work/test-audit-2026-10-15/p13-pilot.md`); three were red on main. The
  `dovi_tool`-backed ones skip without `dovi_tool`.
- Gates: fmt, clippy `-D warnings`, full workspace test on 38ff64f; only allowed skips.
- Evidence: `~/mkvdovi-work/p13-cm-v29-2026-10-15/` (`run.sh`, `run.log`, `run-v29.log`,
  `capture-v29-gen.log`, `compare-*.log`).
- Open for the owner: should v29 RPUs carry neutral L2 trims? v40 writes them; v29 never did.

### 2026-10-15: P11, `--mdfix` dropped-levels notice

Closes P11's open step. Notice only: no change to any generated RPU, `extra.json` or resume
fingerprint.

- Code: `rpu_check::sample_rpu_windows` also collects `AuthoredLevels` (non-neutral L2 targets,
  non-neutral L3, L4, distinct L5, L6, non-neutral L8 indices, L9, L10 custom targets, L11, L254,
  L255). After each "Rebuilding … (--mdfix)." line (MEL and Profile 8),
  `pipeline/mdfix_notice.rs::print_mdfix_notice` prints a warning header and one line per level it
  replaces or drops, compared with what the rebuild writes (L9 from `--source-primaries` or
  MediaInfo, L11 from `--content-type`/`--reference-mode`, L254 (0,2)). A failed sample gives a
  general notice; `-q` hides it. `Args::trim_targets_nits` is now the one `--trim-targets` parser.
- Corpus census (18 development cuts with retail RPUs): of the `--mdfix`-eligible ones, 8 Profile 7
  MEL cuts are CM v2.9 with non-neutral L2 (plus L4, L5, L6); 2 Profile 8.1 cuts are CM v4.0 and
  also carry L3, L8, L9, L11 and L254.
- Real inputs: r4 Skyfall (P7 MEL, CM v2.9) names L2 at 100 nits replaced, L4 dropped, L6 not taken
  from the source RPU. r5 Inside Out 2 (P8.1, CM v4.0) names L2 at 100/600/1000 nits replaced, L3
  neutral, L4 dropped, L6, L8 at 100 nits dropped; L9, L11 and L254 equal, no line. Profile 8
  without `--mdfix` prints no notice. r4 and r5 `--mdfix` and the d1-hotd default capture are
  identical to the 0.6.0 baselines (`scripts/rpu-baseline.sh compare --require-identical-l1`,
  PASS).
- Gates: fmt, clippy `-D warnings`, full workspace test, no unexpected skips. Unit tests:
  `rpu_check::tests::authored_levels_*`, `distinct_l5_and_l11_values_are_all_kept`,
  `custom_l8_targets_come_with_their_l10`, `windows_accumulate_into_one_summary`, 13 tests in
  `pipeline/mdfix_notice.rs`, `cli::tests::trim_targets_parse_as_nits_in_order`.
- Found on the way, not fixed: P12 (`--mdfix` ignores the source RPU's L6; r5 `source_min_pq` 7
  becomes 62) and P13 (`--cm-version v29` writes a CM v4.0 RPU).
- Evidence: `~/mkvdovi-work/p11-mdfix-notice-2026-10-15/` (`run.sh`, `run.log`, `compare-*.log`).

### 2026-10-14: P9, peak parity for the other `--peak-source` values

Closes P9's open item "peak parity with `dovi_tool` is measured for the `histogram` source only".
Measurement only, no code change. Run on main f5d4ccc's code (mkvdovi and hdr_analyzer_mvp 0.6.0
+cuda, dovi_tool 2.3.4, hdr10plus_tool 1.7.2).

- Method: per source X and cut, the default HDR10+ path with `--peak-source X` (dovi_tool computes
  the peak) against `--hdr10plus-l1 hybrid --peak-source X --analysis-quality accurate` with a fresh
  analysis. The scorer ports `hdr10plus_peak_nits`, `hdr10plus_peak_code` and `build_pieces` and
  rebuilds every piece and fallback (range and reason) from `truth/hdr10plus.json` and the sidecar,
  independently of the log, which prints only the first 10 fallback ranges. Self-tested on the
  `histogram` captures of the hybrid-flag run (0 mismatches).
- Cuts: h1 Deadloch beach-day and shoreline-night, the DV-free remuxes of the two The Shining cuts
  (MaxSCL nonzero), and h4 Alita airlock-night and h5 Alien derelict-chamber (MaxSCL 0 on every
  frame).
- Result, PASS on all 18 runs: the derived fallbacks equal mkvdovi's report (counts per reason and
  the printed prefix); the hybrid max equals `dovi_tool`'s on every non-fallback frame (8,938 frames
  under `histogram99`, 6,034 under each `max-scl*`); fallback frames carry the enclosing analyzer
  scene's max after the 2081 floor (76 pieces); min and avg follow the rule after the generator's
  clamps. The source changes the peak on 37, 41 and 40 of the 42 parity-cut pieces, so the runs
  discriminate. Under `max-scl*`, every Alita and Alien piece falls back with "HDR10+ peak is 0"
  (18/18, 20/20). `--boost` writes the same RPU as `--peak-source histogram99`.
- Not triggered by any cut: the `missing`, `malformed` and below-average fallbacks (unit tests in
  `hybrid.rs` cover them). Peak against retail is still not scored.
- Evidence: `~/mkvdovi-work/p9-peak-parity-2026-10-14/` (README, `run.sh`, `score.py`, `score.md`).
- Guard: the unit test `hdr10plus_peak_sources_follow_dovi_tool` (`mkvdovi/src/pipeline/tests.rs`)
  pins the mirror for `histogram99` (last distribution value, not the largest), `histogram` and
  `max-scl`. It does not prove parity with `dovi_tool`; re-run `run.sh` and `score.py` after a
  `dovi_tool` bump. Of the HDR10+ development cuts, d2 Patriot also has nonzero MaxSCL; it was not
  run.

### 2026-10-14: P9, the hybrid flag

Closes P9's open step "the hybrid flag" as the opt-in `mkvdovi --hdr10plus-l1 hdr10plus|hybrid`
(default `hdr10plus`, output unchanged). Branch `feat/p9-hdr10plus-hybrid`; code in
`mkvdovi/src/pipeline/hybrid.rs`, e2e `mkvdovi/tests/hdr10plus_hybrid.rs`.

- Design (owner decisions 2026-10-14): an HDR10+ input under the flag runs the analyzer. The
  sidecar's scenes become the union pieces (HDR10+ starts ∪ analyzer cuts), so `generate_extra_json`,
  `--verify`, the stale-RPU check, L5 and L6 take them unchanged. Average: mean of the per-frame
  max-RGB codes, rounded half away from zero (the 2026-10-13 pre-registered rule). Minimum: min of the
  per-frame codes. Peak: `nits_to_pq_12_bit(round(nits))` of the HDR10+ scene's first frame, as
  `dovi_tool generate --hdr10plus-json` does. Fallback to the enclosing analyzer scene's max when
  the peak is missing, 0, not finite, above 10000 nits, or not above the average after the 2081
  floor; each fallback is reported.
- Refusals per file, source kept: `--analysis-quality fast`; a malformed HDR10+ scene list or one
  whose frame count differs from the stream's; measurements that cannot carry the hybrid (reused
  candidates are re-analyzed). `hybrid` with `--legacy-madvr-l1` is refused at startup. Resume
  appends ` hdr10plus_l1=hybrid` only for an HDR10+ input under the flag. `release.yml` pins
  `hdr10plus_tool` 1.7.2 so the e2e test runs in the release test job.
- Evidence: `~/mkvdovi-work/p9-hybrid-2026-10-14/` (README, `C/score.md`, `versions.txt`; mkvdovi
  and hdr_analyzer_mvp 0.6.0 +cuda at e14e514, dovi_tool 2.3.4, hdr10plus_tool 1.7.2).
  - Default path: `scripts/rpu-baseline.sh compare --require-identical-l1` against 0.6.0, 9/9 exit 0
    (h1 HDR10+ without the flag included).
  - HDR10+-only cuts (integration gate; `truth.l1` is null, so pipeline and plausibility only): h1
    beach-day 14 pieces, h1 shoreline-night 23, h5 derelict-chamber 20, h5 nostromo-corridor-dark 1.
    All convert, `--verify` passes, 0 fallbacks under the default histogram peak source.
  - Development tier: DV-free remuxes (`dovi_tool remove`, mkvmerge; HDR10+ equal to
    `truth/hdr10plus.json`) of the two Alita and two The Shining cuts at `--analysis-quality
    accurate`. Per-frame arrays equal to the 2026-10-13 run; 0 mismatches between delivered min/avg
    and the rule after the generator clamps; delivered max equal to the default HDR10+ path on every
    frame; 0 fallbacks; `--verify` passes.

| Delivered avg vs retail (clamped MAE, codes) | Above floor | All frames | 2026-10-13 U |
|---|---|---|---|
| Alita pooled (1,469 / 2,920 frames) | 37.58 | 18.91 | 37.6 / 18.9 |
| airlock | 29.56 | 3.86 | 29.6 |
| Iron City | 38.78 | 34.00 | 38.8 |
| Shining hedge maze | 79.87 | 79.87 | 79.9 |
| Shining mountain road | 21.49 | 21.49 | 21.5 |

- Not scored: peak against retail (not pre-registered). Peak parity with `dovi_tool` holds for the
  `histogram` source only. Open: holdout HDR10+ scoring before a default change; sidecar v6 with a
  per-frame max and the analyzer's resolved `--peak-source`.
- Gates on d93de4d: fmt, clippy and test pass. Pre-PR fixes: overflow check on the scene frame
  numbers; only `hybrid` conflicts with `--legacy-madvr-l1`, checked after parsing.

### 2026-10-14: P7, full-range PQ refused in mkvdovi

Closes P7's open step ("for PQ, normalize full-range input or refuse it") as a refusal in
`mkvdovi`; the analyzer's own full-range warning (`hdr_analyzer_mvp/src/pipeline.rs:412`) is
unchanged.

- Scope (owner decisions 2026-10-14): every input whose Profile 8.1 RPU mkvdovi generates, i.e.
  HDR10 (with or without measurements), HDR10+, and Profile 7 MEL / Profile 8 only under `--mdfix`.
  Range only: the matrix and primaries of PQ input are not checked. Untagged range is accepted
  silently. The MEL fast path (authored RPU passed through) is not checked. A Profile 8 input with an
  HLG base layer under `--mdfix` keeps the existing 8.4 `--mdfix` refusal.
- Refusal point: in `convert_file` next to the HLG contract (`needs_pq_range_check`), before the
  resume fingerprint, so no `mkvdovi_temp_*` directory is created, resumed or discarded, nothing is
  extracted, measured or written, and the source is kept. `resume_settings` is unchanged.
- Sources: MediaInfo effective and `_Original` range, the ffprobe stream, and the first decoded
  video frame from a video-only ffprobe call (`metadata::get_ffprobe_video_json`), because an MKV
  can override a full-range stream as limited in the container (ffprobe stream `tv`, frame `pc`)
  and MediaInfo is optional. Any source naming full range refuses; the error lists every tag read.
  Code: `metadata::pq_range_contract` / `check_pq_range_contract` and the shared
  `resolve_colour_field` in `mkvdovi/src/metadata/format.rs`; the HLG contract uses the same
  resolver and is unchanged.
- Tests: six unit tests in `mkvdovi/src/metadata/tests.rs` (every spelling and source refused,
  conflicting tags refused, limited and untagged accepted, one tool missing, matrix and primaries
  ignored), `pq_range_check_covers_exactly_the_generated_8_1_rpus` in
  `mkvdovi/src/pipeline/tests.rs`, and e2e `mkvdovi/tests/pq_input_contract.rs`
  (`full_range_pq_is_refused_before_any_work`;
  `container_override_of_full_range_pq_is_refused_without_mediainfo`, audio track first, MediaInfo
  hidden).
- Gates on a733804: fmt, clippy and `cargo test --workspace` pass (344 tests, only allowed skips).
  Pre-PR panel (three Opus lenses, Fable 5.1) and Gemini 3.8 Flash: no findings.
- RPU baselines: `~/mkvdovi-work/rpu-baseline/p7-full-range-pq-a733804/` against 0.6.0, 9/9
  byte-identical, gate exit 0. Hand check with the installed binary: full range refused with the
  source kept, limited range converts.
- No CUDA parity or L1 regression gate: no analyzer path changed.

### 2026-10-13: E13 step 4, `convert_file` split by phase

Behavior-preserving function extraction in `mkvdovi/src/pipeline/`; no user-visible change.
`pipeline/mod.rs` went from 1037 to 409 lines; `convert_file` is about 270 lines of orchestration.

- New modules: `temp_dir.rs` (`locate_temp_dir`, `settle_leftover_temp_dir`, `prepare_temp_dir`),
  `measure.rs` (detection report, unsupported exit, `acquire_measurements`,
  `find_reusable_measurements`, `run_fresh_analysis` with the analyzer `--help` composer probe, the
  seam for the P9 hybrid flag), `config.rs` (`prepare_configuration`, `withdraw_stale_rpu`) and
  `deliver.rs` (`extract_base_layer`, `inject_rpu`, `mux_output`). The MEL fast path moved to
  `dovi_steps::convert_mel_fast_path`. `convert_file` ends through `finish_success`, which folds the
  duplicated cleanup (an E13 simplification candidate).
- Tests: 27 new unit tests (4 tool-free `convert_file` characterization, 8 temp-dir, 7 measure,
  4 `withdraw_stale_rpu`, 4 delivery); 181 mkvdovi unit tests in total.
- Gates on d7c080d: fmt, clippy and `cargo test --workspace` pass (log
  `~/mkvdovi-work/rpu-baseline/e13-step4-d7c080d/workspace-test.log`); `hlg_profile84` and
  `open_gop_start` ran without skips; the corpus classification test passed (174 s).
- RPU baselines: 9 stems (default d1, g3, h1, r1, r2, r4; mdfix r4, r5; preset g3) captured in
  `~/mkvdovi-work/rpu-baseline/e13-step4-d7c080d/` and compared with
  `~/mkvdovi-work/rpu-baseline/0.6.0/`: `compare --require-identical-l1` exit 0 and `RPU.bin`
  byte-identical for all 9; mkvdovi's own log lines identical after normalizing timings and paths.
  Covers Profile 7 MEL, Profile 8 `--mdfix`, HDR10, HDR10+ and HLG bt2100 and preset. The only full-log
  difference is one analyzer stderr line interleaved differently on g3.
- No CUDA parity or L1 regression gate: no analyzer path changed.

### 2026-10-13: P8 playback test, the LG OLED C9 applies the RPU composer

The owner viewed the P8 test set on an LG OLED C9 with Plex on the TV and with Plex on an Nvidia
Shield TV Pro; the result was the same on both. The set was built on 2026-10-11 with 0.6.0-rc.1
plus #41 (main 8db4ad6), and `--verify` passed on every mkvdovi output.

- Files: a broadcast HLG clip (Blue Lights, 3026 frames) and a synthetic test pattern (800 frames,
  four still pages: superwhite greys, 100% and 75% colours, dark greys with 25% colours, sub-black),
  each as the HLG source, `--hlg-composer preset` (A), `--hlg-composer bt2100` (B) and a canary (C).
  Within a group the HLG base layer is byte-identical; only the RPU differs. The canary is B's RPU
  with both chroma MMR constants shifted by −0.0625 (`fit_hlg_composer canary-rpu`), muxed like
  mkvdovi does. A decoder that applies the RPU composer shows the picture strongly green (libplacebo:
  mid grey 1808/1808/1808 becomes 1377/2023/1258 in 12-bit PQ R/G/B); one that ignores the composer
  shows normal colours. `canary-check` confirmed the shifted mapping on every frame of the RPU
  extracted from both muxed canary files.
- The owner's report, per file:
  - Canary, clip: "full green", Dolby Vision badge.
  - Canary, pattern: "first green bars, then different colors, then green boxes, with two red and one
    dark blue, then green columns", Dolby Vision badge.
  - A (preset), clip and pattern: yellow tint on greys, Dolby Vision badge.
  - B (bt2100), clip and pattern: no tint, "looks good", Dolby Vision badge.
  - Pattern HLG source: played as SDR (HLG is signalled in the VUI; a player detection matter, not
    followed up).
- Result: the C9 applies the composer in the RPU. The canary turns an unchanged base layer green,
  and A and B differ the way their composers do (A tinted, B neutral). `--hlg-composer bt2100` stays
  the default; the release that would have switched the default back to `preset` is not needed.
- Hue: the libplacebo SDR render predicted lavender mid greys and olive dark greys for the preset;
  the owner saw yellow on the C9. Recorded, not explained.
- Not covered: whether devices evaluate the composer at `code / 1023` or `code / 1024` (WS6; 5.9
  codes, below what this test can show); TV firmware, picture mode and HDMI path (not recorded);
  devices other than the C9.
- Work files, viewing guide and reference renders: `~/mkvdovi-work/p8-playback-2026-10-11/`
  (local).

### 2026-10-13: P9, scene list for the pixel average

The P9 design step is done. A hybrid HDR10+ → Profile 8.1 mode that takes the average from pixels
lands about 19 codes from the retail L1 average per frame on the two Alita cuts (pooled MAE over
all frames, after the generator's 819 average floor). Today's HDR10+-derived average lands
338 codes away. The 19 codes depend on that floor: the raw measured average is 147 to 148 codes from
retail over all frames, because on the floor frames it reads about 259 codes below 819. Above the
floor, raw and clamped scores are the same for H, A, U and R. Which scene list carries the average
matters little on these cuts: the HDR10+ scenes (H), the analyzer's cuts (A) and their union (U)
are within about 1.5 codes of each other (1.51). By the pre-registered rule the hybrid mode
uses U. A is the numerical best, and no HDR10+ boundary added a picture cut that the analyzer
missed.

**Method.** The rule was registered in `method.md` before any scoring. Each candidate list
partitions the cut into pieces. A piece's average is the mean of the frame codes
`avg_max_rgb_pq_12bit`, rounded half away from zero; every frame of the piece gets that value.

- **Cuts.** The two Alita: Battle Angel cuts (airlock night, Iron City day) carry Dolby Vision MEL
  and HDR10+ from the same master. Their retail L1 is the reference per frame (scoring only). The
  two The Shining cuts support the result but take no part in the decision.
- **Analyzer.** v5 runs with mkvdovi's `accurate` flags, crop on. Every per-frame array and scene
  list is identical to the step-0 runs.
- **Today's path (S).** A DV-free remux of each cut (`dovi_tool remove`; the HDR10+ SEI equals the
  corpus JSON) went through the installed `mkvdovi` ("Detected: HDR10+"); the L1 was exported from
  its RPU.
- **Frame alignment.** Frame counts agree across decoder, sidecar, HDR10+, retail CSV and S RPU,
  with `leading_skipped_frames` 0.
- **References outside the decision.** R is the retail scene refreshes, an oracle. F is the
  per-frame values with no piece average.
- **Scores.** Errors against the retail average, raw and clamped (average ≥ 819, as the generator
  writes). The primary score is clamped MAE on frames where the retail average is above 819.
- **Rule.** Near-best = within 5 codes of the best primary score; U is preferred inside that set.
  The winner must also pass an all-frame regression gate, be near-best on each Alita cut, and win
  under both rounding variants. V1 is the unrounded mean; V2 uses the sidecar's own scene averages
  for A.
- **Scoring.** Two scorers implemented it independently and agree to 0.01 code on every number.
  A methods review, a provenance review (22 piece values recomputed by hand) and Codex
  (gpt-6.1-sol, high) found no error that changes the verdict.

| Alita pooled, clamped | H | A | U | R (oracle) | F (per frame) | S (today) |
|---|---|---|---|---|---|---|
| MAE, retail above floor (1,469 frames) | 38.3 | **36.8** | 37.6 | 32.0 | 63.8 | 267.7 |
| MAE, all frames (2,920) | 19.3 | **18.5** | 18.9 | 16.1 | 32.5 | 338.4 |
| Bias, above floor | −19.3 | −19.3 | −19.3 | −19.2 | −12.4 | +267.7 |
| p95 / max \|error\|, above floor | 70 / 137 | 86 / 152 | 86 / 152 | 59 / 86 | 231 / 331 | 347 / 405 |
| Floor frames lifted above 819 | 0 | 0 | 0 | 0 | 35 | 1,451 |
| *Raw (no floor):* MAE, all frames | 148.0 | 147.2 | 147.6 | 144.8 | 165.2 | 338.4 |
| *Raw:* bias, floor frames (1,451) | −259.1 | −259.0 | −259.0 | −259.0 | −259.1 | +410.0 |
| *Raw:* MAE, above floor | 38.3 | 36.8 | 37.6 | 32.0 | 70.7 | 267.7 |

Per cut (clamped MAE above floor; H / A / U):

- airlock: 28.4 / 29.6 / 29.6 (191 frames);
- Iron City: 39.8 / 37.9 / 38.8 (1,278 frames).

On the Shining cuts (all frames above floor), the scores are:

- hedge maze: 83.0 / 79.9 / 79.9;
- mountain road: 21.5 for all three.

S stays 336 to 460 codes away on both Shining cuts.

Findings:

- **The measured average is the gain; the scene list is not.** H, A and U differ by about 1.5 codes on
  the primary score, against a 5-code margin. A is lowest on primary and all-frame MAE; H has the
  lowest p95 and maximum error. U wins only by the pre-registered preference: it keeps the HDR10+
  boundaries a hybrid peak needs. Read it as "U does no measurable harm", not "HDR10+ boundaries
  help".
- **What decided it is a handful of boundaries in one cut.** On airlock, A equals R exactly
  (18 pieces). Five H scenes hold several shots. Four of them have retail 819, so the clamp hides
  them. The fifth, 1271–1461, holds all 191 above-floor frames of the cut (retail 940 and 953 in
  its two shots); there H's single value, 912, lands closer than A's split at 1456 (910 / 969),
  which is why H scores 28.4 against 29.6 on airlock. On Iron City, U is A plus one H start, frame 1044. That start lies inside retail shot
  999–1081, and splitting there costs U 1,125 code-frames. Iron City contributes 1,278 of the
  1,469 primary frames.
- **Today's HDR10+ average reads high everywhere.** S is +268 codes above floor and +410 on every
  floor frame, where it writes 1229 against retail 819; none of its floor frames stay at 819.
  This repeats the 2026-10-03 finding on four more cuts from two titles.
- **Rounding does not matter.** V1 and V2 pick U too; V2 differs from the main variant in one A
  piece by one code.
- **A constant crop or calibration shift does not change the winner under the rule.** Shifts of
  0 to 40 codes keep the spread under 2 codes. The numerical order can change: A is best up to
  +35 codes, U at +40.
- **Minimum.** Retail min is 0 on every frame, so this data cannot choose a rule for the minimum.
  The generator writes it as at most 12 codes anyway.

Limits:

- Two cuts from one title decide the result, and the analyzer was developed on this corpus, so
  A's near-oracle partition may be in-sample. A case where the union rescues a cut the analyzer
  misses was never observed. Holdout HDR10+ cuts would test it.
- The crop convention of the retail L1 is unknown. The scores hold for the committed crop;
  another crop changes the mean's denominator and needs rescoring.
- Peak was not evaluated. mkvdovi's default HDR10+ peak source is the histogram
  (`DistributionValues`), not MaxSCL (`pipeline/hdr10plus.rs:84`).
- The scores measure agreement with retail metadata in PQ codes: neither displayed-picture units
  (WS7) nor playback.
- The model omits the generator's upper average clamp (`max_pq − 1`); every frame average here is
  far below it.

Where: `method.md`, the runs, both scorers' scripts and results, and the review checks are in
`~/mkvdovi-work/p9-scene-list-2026-10-13/`, outside the repository.

### 2026-10-11: P6 and E7, L6 light-level fixes

The three L6 defects the E13 step 2 tests found on 2026-10-07 are fixed on branch
`fix-l6-zero-light-levels`. No L1 change.

- P6, container 0: when the MKV Colour element states MaxCLL or MaxFALL 0, MediaInfo reports that
  0 and moves the stream's value to `MaxCLL_Original`/`MaxFALL_Original`. `track_light_level`
  (`mkvdovi/src/metadata/static_metadata.rs`) reads the `_Original` field when the container value
  is missing or 0; a non-zero container value still wins. The pinned tests were flipped and renamed
  (`static_metadata_reads_the_stream_max_cll_behind_a_zero_container_value` and its MaxFALL twin, a
  clip with 812/213 nits, plus a check of the L6 in the generated `extra.json`), and
  `track_light_level_reads_the_stream_value_behind_a_zero_container_value` is a hermetic test.
- P6 minor, `Details.txt`: `parse_details_number` reads either decimal mark. With both marks the
  last one is the decimal mark; a lone `,` or `.` that groups three digits is a thousands separator
  (`1,000`, `1.000` → 1000), else a decimal mark. A value with three fraction digits (`812.500`) is
  read as grouped, because light levels are whole nits; this rule came from the pre-PR review (one
  P3, found by all four reviewers). The Codex review then found that it read `812.000` (812 on
  main) as 812000 (P2); 251b294 bounds it by the PQ peak: grouping applies only while the value
  stays within 10,000 nits (`10.000` → 10000), above it the mark is a decimal mark (`812.000` →
  812, `812.500` → 812.5, `12,500` → 12.5), and `1,000,000` / `1.000.000` do not parse.
- E7: `assert_rpu_invariants` (`mkvdovi/src/verify.rs`) takes `passthrough` (`delivery.is_none()`;
  only the MEL path calls `verify_post_mux` without a delivery). There, L6 MaxCLL/MaxFALL 0 is a
  warning; generated RPUs, missing or malformed fields and MaxDML 0 still fail. Tests:
  `rpu_invariants_warn_on_zero_light_levels_only_in_a_passed_through_rpu` and
  `rpu_invariants_reject_zero_mastering_peak_and_missing_light_level_in_a_passed_through_rpu`.
- Gates on 251b294: fmt, clippy, workspace tests (303 passed, only allowed skips). No analyzer or
  decode path touched, so no CUDA parity or L1 gate.
- End to end: `scripts/rpu-baseline.sh capture` with `--verify` of the r4 Skyfall MEL cut
  (`~/mkvdovi-work/rpu-baseline/refactor-e6d63ed/inputs/r4-skyfall-macau-casino-entrance.mkv`)
  passes with the two L6 0 warnings (it failed at e6d63ed); 1457 RPU frames, in
  `~/mkvdovi-work/rpu-baseline/l6-fix-e052c3d/default/r4-skyfall-macau-casino-entrance`. This is
  the r4 MEL default baseline E13 step 4 waited for. The d1 HDR10 capture
  `~/mkvdovi-work/rpu-baseline/l6-fix-e052c3d/default/d1-hotd-s01e06` is identical to
  `refactor-e6d63ed/default/d1-hotd-s01e06` (`compare --require-identical-l1` PASS).

### 2026-10-08: P9 step 0, HDR10+ scene boundaries against the picture

P9 step 0 is done: on every HDR10+ cut with enough boundaries, HDR10+ metadata frame n describes
picture frame n (offset 0). The HDR10+ scene list is a separate question: it lines up with the
picture, but it is not a shot list.

Method. The eight HDR10+ development cuts (Deadloch ×2, Alita ×2, The Shining ×2, Alien ×2) were
re-analyzed with the v5 analyzer (`0.5.1 (+cuda)`) in two configurations: the corpus peak flags
(`--hwaccel cuda --transfer pq --downscale 1 --disable-optimizer --no-crop`) and what
`run_hdr_analyzer` passes under `accurate` (`--downscale 1 --sample-rate 1 --optimizer-profile
conservative --hwaccel cuda`). Every sidecar is version 5 with `analysis.gpu: true`, and on every cut
decoded frames = `source.stream_frames` = HDR10+ JSON length, with `leading_skipped_frames` 0. The
HDR10+ JSON was extracted the way mkvdovi does it (`ffmpeg -c:v copy -f hevc`, then `hdr10plus_tool
extract -i`, `pipeline/hdr10plus.rs`). It is identical to the corpus JSON on all eight cuts, down to
every per-frame `LuminanceParameters`.

`AverageRGB` holds one value per HDR10+ scene on all eight cuts, so per-frame correlation cannot
show an offset; only scene boundaries can. For each cut, HDR10+ scene starts (frame 0 excluded) were
compared with the analyzer's cuts at offsets −5…+5. `aligned` means best offset 0, at least 3
matches, and every other offset at most half as many; fewer than 3 non-zero starts is
`inconclusive` in the scan. A cut with fewer than 3 starts still counts as aligned by
corroboration when every start matches at offset 0, no other offset matches, and each start is
also in the retail RPU and visibly a cut exactly at n. The Shining mountain road (2 starts, scan
verdict `inconclusive`) is the one cut aligned this way. 25 boundaries that at least one source
lacks (HDR10+, the analyzer or, on the Alita and Shining cuts, the retail RPU's scene refreshes),
plus the two Shining mountain road starts, were checked by eye on four labelled frames n−2…n+1. Frame indices were
verified by joining `showinfo` before and after `select` on pts. One reviewer per cut classified the
frames, and a second reviewer tried to refute the verdicts.

| Cut | Non-zero HDR10+ starts | Match at k = 0 | Any other k (−5…+5) | Verdict |
|---|---|---|---|---|
| Deadloch beach day | 13 | 13 | 0 | aligned; the delivered RPU (E13 baseline) has the same 14 starts |
| Deadloch shoreline night | 21 | 20 | 0 | aligned |
| Alita airlock night | 12 | 12 | 0 | aligned; also 12/12 against the retail RPU |
| Alita Iron City day | 15 | 14 | 0 | aligned; 13 of 15 against the retail RPU, which lacks 1044 and 1168 (1168 is in the analyzer's cuts) |
| The Shining mountain road | 2 | 2 | 0 | aligned by corroboration: 264 and 1001 are in the RPU, in the analyzer's cuts and visually a cut exactly at n |
| Alien derelict chamber | 18 | 12 | 0 | aligned |
| The Shining hedge maze | 0 | – | – | inconclusive (one HDR10+ scene) |
| Alien Nostromo corridor | 0 | – | – | inconclusive (one HDR10+ scene) |

Both analyzer configurations give the same cuts on every cut. The scan and the visual check found no
systematic shift and no confirmed off-by-one; Alien derelict 298 stays ambiguous (the change may start
at 297, or be a whip pan), and the analyzer has no cut there to compare.

Boundary coverage, after the visual check:

- **HDR10+ scenes that span several shots:** 11 real picture cuts lie inside an HDR10+ scene:
  Alita airlock 58, 640, 926, 1120, 1456 (5 of 13 scenes, 54% of the frames); Alita Iron City 108,
  1082, 1123, 1381 (3 of 16 scenes, 38%); Shining hedge maze 1178 (the single scene); Alien
  derelict 292 (scene 270–297). In total 2,835 of 11,841 frames (24%) sit in an HDR10+ scene that
  holds more than one shot. A per-scene average taken over such a scene mixes shots.
- **HDR10+ starts without a picture cut:** Deadloch shoreline 709 and Alien derelict 323, 332,
  1008, 1393 split a shot (motion, a flare). Alien 1026 is ambiguous: a camera move with a lens
  flare, most likely the same shot. Alien 298 is a cut at low confidence (fast, dark handheld
  motion).
- **HDR10+ is the only source with a real cut:** Alita Iron City 1044, a different take of the
  same close-up (medium confidence, confirmed by the second reviewer), which both the analyzer and
  the retail RPU miss. Alita Iron City 1168, which HDR10+ and the analyzer share but the RPU lacks,
  was looked at on one sheet after the two-reviewer check, not by the reviewers: same framing, the
  light drops, undecided. It does not affect the alignment verdict.
- **The analyzer:** it misses Alita 1044, 1123 and 1381 (all `below-threshold`: they fail
  `score > 3.0` or `score > 16 × baseline`, `analysis/scene.rs:125-129`; no miss is due to the
  12-frame minimum scene length) and cuts once inside a shot (Deadloch shoreline 456, an arm
  passing the camera). Evidence for E4.
- **The retail RPU shot list is not a shot list:** on The Shining mountain road, 5 of its 7
  non-zero scene refreshes fall inside a shot where the opening credits change: 122 in the shot
  0–263, 303, 374 and 551 in 264–1000, 1381 in 1001–1460. Only 264 and 1001 are picture cuts. Corpus `truth/shotlist.txt` with `shotlist_origin: rpu-scene-refresh`
  needs that caveat when it scores scene detection.

What this means for P9. Taking pixel measurements onto the HDR10+ frame grid needs no shift. But a
hybrid mode that takes the scene list from HDR10+ and the average from pixels would average across
shots in about a quarter of these frames and split shots elsewhere. The next P9 design step has to
decide which scene list carries the pixel average: HDR10+, the analyzer's cuts, or their union with
the HDR10+ peak spread over the pieces. It also has to say what that does to the L1 average on the
Alita cuts, where the retail RPU is the reference.

Limits. HDR10+ values are scene-constant, so the order of frames inside a scene cannot be tested,
and does not matter for L1. Alita and The Shining carry Dolby Vision as well and take the MEL path
in mkvdovi (`metadata/format.rs:52`), so they test the alignment, not mkvdovi's HDR10+ path.
Three HDR10+ titles from discs and one from a streamer; no open-GOP start among them.

Where: evidence (runs, `align.py`, `alignment.json`, `disputed.json`, `visual.json`, frame sheets)
in `~/mkvdovi-work/p9-step0-2026-10-08/`, outside the repository.

### 2026-10-07: E13 step 3, mkvdovi module split

E13 step 3 is done. Four commits, each a pure move with no behavior change:

- Inline tests moved to `mkvdovi/src/metadata/tests.rs` and `mkvdovi/src/pipeline/tests.rs`.
- `metadata.rs` split into `metadata/{mod,format,probe,rpu_config,sidecar,static_metadata}.rs`;
  `pipeline.rs` into `pipeline/{mod,analyzer,dovi_steps,hdr10plus}.rs`. Re-exports keep every
  `metadata::X` and `pipeline::X` path valid.
- `pipeline/mod.rs` stays at 1037 lines, over the 800-line limit: `convert_file` alone is about
  900 lines, and step 4 splits it by phase.
- Gates on 281b927: fmt, clippy (also `--features cuda`), workspace tests (result lines and the 5
  `Skipping` lines identical to main@f104c78), the corpus classification test
  (`MKVDOVI_CORPUS_DIR`), the L1 regression gate without `--update`: all pass. All 8
  `scripts/rpu-baseline.sh compare --require-identical-l1` runs against
  `~/mkvdovi-work/rpu-baseline/refactor-e6d63ed/` pass (default d1, g3, h1, r1, r2; mdfix r4, r5;
  preset g3); unchanged main@f104c78 also passed all 8 before the move. Logs in
  `~/mkvdovi-work/rpu-baseline/e13-step3-281b927/proof/` and in the PR body.
- Still open: E13 steps 4-5.

### 2026-10-07: E13 step 2, refactor safety net

E13 step 2 is done. It adds the checks the pure-move splits of steps 3-5 are judged by, and
changes no production code: every Rust hunk is in a `#[cfg(test)]` module or under `tests/`.

- 34 new characterization tests: `mkvdovi/src/metadata.rs` (format detection, static L6, the whole
  `extra.json`), `mkvdovi/src/pipeline.rs` unit tests (source retention, output naming), and one
  e2e test in `mkvdovi/tests/hlg_profile84.rs`,
  `successful_hlg_conversion_deletes_the_source_and_the_temp_dir`.
- Mutation-checked during development. `metadata.rs`: 69 of 75 mutants caught; the survivors are
  equivalent or reachable only by the opt-in corpus test. `pipeline.rs`: the unit tests on
  `finish_success`/`should_keep_source` missed two mutants, both in the production deletion path.
  For non-DV inputs, source deletion and temp cleanup are an inline copy at the end of
  `convert_file`; `finish_success` is called only by the Profile 7 MEL fast path. The new e2e test
  covers that copy: removing its `fs::remove_file(input_file)` or `remove_dir_all(&temp_dir)` makes
  it fail.
- The opt-in test `corpus_cuts_are_classified_like_their_manifests` (`MKVDOVI_CORPUS_DIR`)
  classifies all 45 development cuts like their manifests.
- Final-RPU baselines captured at main@e6d63ed in
  `~/mkvdovi-work/rpu-baseline/refactor-e6d63ed/{default,mdfix,preset}`: HDR10, HDR10+, HLG with
  `bt2100` and `preset`, two MEL incl. an open-GOP start, `--mdfix` on MEL and Profile 8.
  `scripts/rpu-baseline.sh compare --require-identical-l1` of each baseline against itself exits 0.
  The capture of `--mdfix` runs now finds the `*.mdfix.DV.mkv` output.
- Tooling: the CUDA gate in `.claude/workflows/pre-pr-panel.js` also matches module directories
  (`pipeline/` like `pipeline.rs`); the Stop hook notes a touched `.rs` file over 800 code lines
  once per session and compiles a touched `.cu` kernel with `nvcc -ptx`; module-size rule in
  CLAUDE.md.
- Gates on f950ca8: fmt, clippy, test (no unexpected skips); all pass. No CUDA or L1 gate required
  (no analyzer path touched).
- Still open: E13 steps 3-5.

### 2026-10-06: P1, E1, CUDA as the main pipeline

mkvdovi now treats CUDA as the main analysis pipeline. An explicit `--analysis-quality balanced` or
`fast` with GPU analysis is kept but warned about: it saves no time (the run is NVDEC-bound), drops
the measured MaxCLL (`fast` also MaxFALL) and is not parity-checked. Under `accurate` (the `auto`
default with GPU analysis), measurements analyzed more coarsely are re-analyzed instead of reused
with a warning; other presets keep the warning. mkvdovi warns when a run that expected GPU analysis
comes back with sidecar `analysis.gpu: false`, and when `--hwaccel cuda` resolves with an analyzer
built without the `cuda` feature. CI lints the analyzer with `--features cuda`; cudarc loads the
driver and NVRTC at runtime, so no GPU or toolkit is needed.

- Evidence: unit tests `coarser_sampling`, `rejects_coarser_sidecar`, `analysis_quality_notice` and
  `gpu_analysis_missing` (`mkvdovi/src/pipeline.rs`); e2e test
  `accurate_reanalyzes_coarser_measurements` (`mkvdovi/tests/hlg_profile84.rs`).
- Gates on d459681: fmt, clippy, clippy-cuda, test (no unexpected skips), `scripts/cuda-parity.sh`,
  L1 regression; all pass, L1 references unchanged. No measurement changes on either backend.
- The CI `cuda` clippy step passed locally with cudarc's build script rerun without nvcc or CUDA
  environment variables, and in hosted CI on #31 (run 37530882715).
- Still open: P1 item 1 (CPU fallback default); E1 GPU runner and NVRTC compile-only spike; E2
  addition; E12.

### 2026-10-06: E11, `l1_diff` and open-GOP cuts

E11 is done. A cut that starts at a CRA has RASL pictures no decoder outputs; sidecar v5 records
them, and our frame `i` is stream frame `i + leading`. `tools/l1_diff` paired rows by position
and stopped on the count difference, so such cuts could only be compared in decoded coordinates.

- The sidecar is checked against the `.bin` first: v5 stream fields present,
  decoded + leading = `stream_frames`, every per-frame array of length n.
- Reference frame labels must count up by one. A reference that ends at the last stream picture
  is read in stream coordinates and its rows for the leading pictures are skipped. One labelled
  from 0 with a row per decoded frame (older exports) keeps decoded coordinates and refuses
  `--per-shot` and `--scenes`. Every other count difference is an error, with a hint when no v5
  sidecar was read.
- `--per-shot` and `--scenes` are re-based by the same offset; shots and cuts in the leading
  pictures are dropped and counted, and a cut beyond the reference's frames is an error.
- `--export-reference` labels rows with stream frames (unchanged without leading pictures).

Acceptance gate:

- Synthetic test `tools/l1_diff/tests/open_gop.rs`: a `.bin` of 10 decoded frames with a v5
  sidecar recording 2 leading pictures. A 12-row stream reference scores zero error with its first
  2 rows skipped; `--per-shot` and `--scenes` with a stream shot list match every cut; a
  stream-labelled export reads back with zero error. S+1 rows, a wrong `stream_frames`, a v5
  sidecar without its source fields and a cut beyond the stream are refused; an older sidecar with
  a stream reference gets a hint.
- Gates on 0e5f6da: `tools/l1_diff` fmt, clippy `-D warnings`, 22 unit + 7 integration tests
  pass. `l1-regression` passes in check mode (PQ and HLG synthetic clips, 5/5 scene cuts each);
  `tools/l1_diff/corpus` is unchanged, so export output without leading pictures is
  byte-identical.
- Real material, no new analysis: the three Blade Runner 2049 development cuts have v5 sidecars
  with 2 leading pictures (bitstream: CRA, then 2 RASL pictures, checked with ffmpeg
  `trace_headers`). With a stream-labelled export from this `l1_diff` and their shot lists in
  stream frames, scene cuts match 14/14, 5/5 and 7/7, the same counts as the original
  decoded-frame lists against our decoded scene starts.

Corpus convention (owner decision, 2026-10-06): truth shot lists count stream frames, like the
RPU. Four development lists that were on decoded frames (the three Blade Runner 2049 cuts and G4)
were moved to stream frames.

Still open, supporting evidence only: Joker (the cut with retail L1: 1448 stream frames, 2 RASL,
1446 decoded) and the Champions League cut (G4, 3 RASL) have only v4 runs. Scoring Joker's retail
L1 per frame needs a re-analysis with a v5 analyzer.

### 2026-10-06: P8, spec 4:2:0 decode in the analyzer

The analyzer now measures HLG max-RGB through the spec's 4:2:0 structure (ETSI GS CCM 001
§5.4.2.3.3): the chroma MMR runs once per chroma sample on luma down-sampled with `[1 2 1]` across
two rows, in `code / 1023` f32 arithmetic (`spec-float`), and the composed chroma is upsampled
bilinearly at the stream's chroma location (left, also when unspecified, or top-left; other
locations warn and use left). CUDA runs the chroma pass in a second kernel, `compose_chroma`. New
sidecar names `dovi84-v3` (preset) and `dovi84-bt2100-v1-spec420` (bt2100); the old names are
legacy and re-analyzed; the sidecar stays at version 5. mkvdovi requires the analyzer's `--help` to
name the selected composer's mapping, preset included.

**Gate** (`scripts/validate_hlg_chroma_siting.sh <analyzer +cuda from #29> --gate --cuts
~/mkvdovi-work/corpus/dev`): exit 0, "P8 gate ok", wall 2:34:33. A NaN hole in the script's checks,
found in review, was fixed afterwards in the same PR, with two more check fixes from the Codex
review; the saved outputs re-evaluated with the fixed checks give the same verdicts.

- Synthetic clips (256×256 patterns, left and top-left siting; a letterbox clip with 32-px bars),
  both composers, CPU and CUDA: analyzer against the tool's `spec-float` at its own siting, worst
  |max| 0.000 and |avg| 0.000 codes over 13 frames; per pixel 0 of 851,968 differ, and inside the
  detected crop of the letterbox clip (256×192 at 0,32) 0 of 638,976. CPU and CUDA identical
  (`.bin` bytes, sidecar frames/scenes/light_level, frame statistics). Anchor 2 (tool renderer
  against libplacebo bilinear) within its 4-code tolerance.
- Five HLG cuts, both composers, CPU and CUDA (`gpu: true` on every CUDA sidecar), worst |max| /
  |avg| per frame against `spec-float` at the cut's own siting:

| Cut | Siting | Frames | Worst \|max\| / \|avg\| | CPU = CUDA |
|-----|--------|--------|------------------|-----------|
| d11 Blue Lights S01E02 | left | 2976 | 0.000 / 0.000 | identical |
| g1 Wimbledon 2024 final | top-left | 3051 | 0.000 / 0.000 | identical |
| g2 Glastonbury 2025 | top-left | 1550 | 0.000 / 0.000 | identical |
| g3 The Green Planet | left | 1526 | 0.000 / 0.000 | identical |
| g4 UCL Bayern-PSG (open GOP) | left | 3033 decoded (stream_frames 3036, 3 leading skipped) | 0.000 / 0.000 | identical |

- `HDR_ANALYZER_CUDA_HOST_FRAMES=1` (CUDA analyzes frames downloaded from NVDEC; every CUDA run
  printed that it took this path), g2, the synthetic clips, both composers: "P8 gate ok", 0.000 codes
  worst |max| and |avg| over 1550 frames, per pixel 0 differ, CPU = CUDA identical.

Per-scene diagnostics, variant minus new analyzer, 12-bit codes, largest |difference| over scenes
(`spec-float-nearest` = spec structure with nearest-neighbour upsampling; `spec-fixed` =
`code / 1024`):

| Cut | Composer | `spec-float-nearest` L1 max / avg | `spec-fixed` L1 max / avg |
|-----|----------|------|------|
| d11 | bt2100 | 9.86 / 0.06 | 4.71 / 2.25 |
| d11 | preset | 9.57 / 0.18 | 5.37 / 1.77 |
| g1 | bt2100 | 13.45 / 0.05 | 4.94 / 3.14 |
| g1 | preset | 22.73 / 0.08 | 6.09 / 3.22 |
| g2 | bt2100 | 0.00 / 0.35 | 0.00 / 4.63 |
| g2 | preset | 0.00 / 0.36 | 0.00 / 3.36 |
| g3 | bt2100 | 11.87 / 0.60 | 5.02 / 1.02 |
| g3 | preset | 3.10 / 0.66 | 5.35 / 1.36 |
| g4 | bt2100 | 0.00 / 0.15 | 0.00 / 2.14 |
| g4 | preset | 0.00 / 0.14 | 0.00 / 2.44 |

g2 and g4 sit at the 3079 source-max clamp in every scene, so their L1 max cannot move.

**What it does to L1** (main 71fd03d against this branch; CUDA, `--no-crop --downscale 1
--disable-optimizer`; sidecar per-scene values, new minus old, 12-bit codes; scene boundaries
identical):

| Cut | Composer | Scenes | L1 max: max abs (mean) | avg max-RGB: max abs (mean) | avg luma | min | MaxCLL old → new |
|-----|----------|--------|------------------|------------------|----------|-----|-------------------|
| d11 | bt2100 | 32 | 9 (−0.38) | 0 | 0 | 0 | 905 → 903 nits |
| d11 | preset | 32 | 11 (−0.44) | 1 (−0.16) | 0 | 0 | 925 → 925 |
| g1 | bt2100 | 22 | 15 (−1.41) | 0 | 0 | 1 (−0.09) | 1001 → 1001 |
| g1 | preset | 22 | 19 (−2.18) | 1 (−0.14) | 0 | 1 (−0.14) | 1001 → 1001 |

Luma averages do not move (the luma path is unchanged). Scene L1 max moves by up to 19 codes,
mostly down.

**Other checks.**

- `scripts/cuda-parity.sh`: PASS.
- PQ unchanged: `.bin` and sidecar (timestamps removed) byte-identical between main (71fd03d) and
  this branch on 16 configurations (CPU/CUDA × crop/no-crop × downscale 1/2 × max-RGB/luma) of a
  134-frame 4K PQ clip.
- L1 regression reference: only `tools/l1_diff/corpus/hlg.reference.csv` shot 1 (frames 61–89)
  average 1360 → 1359 (#29).
- mkvdovi by hand: a pre-P8 analyzer is refused up front; a legacy-name sidecar is re-analyzed with
  the "pre-spec 4:2:0" message; `--verify` passes; the source is kept.
- CUDA throughput (RTX 4070, WSL2; `--hwaccel cuda --no-crop --disable-optimizer --transfer hlg`,
  frames ÷ wall time, best of 2 interleaved runs): −0.03% to −1.12% on g1 and d11, both composers,
  downscale 1 and 2 (table in [`CUDA_PIPELINE.md`](CUDA_PIPELINE.md)). NVDEC-bound. Below the 10%
  follow-up threshold; no follow-up item.

Where: [#29](https://github.com/tinof/hdr-analyze/pull/29); [`HLG_COMPOSER.md`](HLG_COMPOSER.md) §9

### 2026-10-06: P8, spec arithmetic measured; decode target `spec-float`

Step 0 of the P8 decode change measured the `bt2100` composer's section 6 criteria
([`HLG_COMPOSER.md`](HLG_COMPOSER.md)) through the spec composer's fixed-point arithmetic, on flat
fields (`fit_hlg_composer report --spec-fixed`). Two deciding criteria fail, so the planned
`spec-fixed` target was dropped by owner decision.

- `bt2100` under `spec-fixed`: neutral R′G′B′ spread 5.891 codes (float decode 0.005), neutral luma
  error 3.57 codes at code 902 (0.64), ΔE_ITP 1.05 (0.11); superwhite 0.03 and the source clamp
  pass. Neutral composed chroma at code 721 is (32751, 32750), 17 LSB below 32768. The preset
  barely moves (spread 172 → 173 codes); it is tinted under either arithmetic.
- Cause: the normalization, not the 16-bit output. ETSI GS CCM 001 §5.4.2.3.2–3 (pp. 18–20) feeds a
  10-bit code into the polynomial and the MMR as `s << 10` on a 2^20 scale, i.e. `code / 1024`;
  the composer was fitted at `code / 1023` (`tools/fit_hlg_composer/src/model.rs`). About 5.78 of
  the 5.89 codes of spread are the moved neutral point, 0.1 the quantization; the luma error is
  entirely the moved variable.
- Checked three ways: the spec text read against `SpecComposer` term by term; an independent
  Python re-derivation from the constants (5.891 and 3.57 exactly); libplacebo, which scales the
  pivots by `1 / ((1 << bl_bit_depth) − 1)` and evaluates on texture values, i.e. `code / 1023`
  with no correction (`libav_internal.h:967-968`). No open-source decoder runs the spec's fixed
  point. CCM 001 defines only BT.1886 and PQ base layers, so spec arithmetic for an HLG base layer
  is an extrapolation.
- Decision: the analyzer takes the spec's structure (MMR at chroma resolution on down-sampled luma,
  bilinear upsampling at the stream's chroma location) with the `code / 1023` f32 arithmetic the
  composer was fitted for and libplacebo uses (`spec-float`). The structure is unambiguous and
  carried up to 17.4 codes of L1 max per scene; the arithmetic moved scene averages by 0.6 to 3.3.
  On flat fields `spec-float` equals the current decode, so section 6 holds unchanged. Which
  convention devices use is a WS6 question; a `code / 1024` decision would be a refit (new
  composer, new RPU).

Where: this file; `fit_hlg_composer report --spec-fixed`

### 2026-10-05: P8, 4:2:0 chroma of the HLG decode

The P8 step "4:2:0 chroma siting of the analyzer's decode against a renderer on non-flat
patterns" is done; it opens a decode change. Planning found that the reference is the spec
composer, not a renderer: ETSI GS CCM 001 v1.1.1 §5.4.2.3.3 down-samples the BL luma to the chroma
positions and runs the MMR at chroma resolution, in integer arithmetic with 10-bit inputs as
`code / 1024`. The analyzer replicates each chroma sample over its quad and reshapes it with each
pixel's own luma (`code / 1023`, f32); libplacebo upsamples chroma first and reshapes per pixel
(`code / 1023`). Tables and method: [`HLG_COMPOSER.md`](HLG_COMPOSER.md) §9.

- New `fit_hlg_composer chroma-siting` (analyzer, spec in the analyzer's arithmetic, spec in its
  fixed point, renderer; nearest or bilinear for chroma location left and top-left) and
  `scripts/validate_hlg_chroma_siting.sh` (synthetic edges, lines, 1×1 to 3×3 highlights, colour
  ramp, flat controls; optional real cuts). Anchors on every run: the tool reproduces the
  analyzer's per-frame maximum exactly and average within 0.5 code; its renderer variant matches
  libplacebo (`upscaler=bilinear`) within 0.32 codes per pixel (`bt2100`) and 3.84 (preset),
  including every pixel around the test highlights.
- Acceptance limit, set in plan mode: per-scene |analyzer − spec| ≤ 4 codes for L1 max and avg on
  every scene of the five HLG cuts, both composers. Measured (`bt2100` on every frame, preset on
  every 4th): L1 max up to 18.3 (`bt2100`) and 18.2 (preset), on Wimbledon; average up to 4.9 and
  3.5, on Glastonbury. Exceeded, so P8 gets the open step "spec 4:2:0 decode in the analyzer".
- The structure (MMR at chroma resolution) accounts for up to 17.4 codes of L1 max and below
  1 code of average; the arithmetic (`code / 1024`) for most of the average (−4.0 codes on flat
  red through `bt2100`, on every pixel). The display's upsampler of the composed chroma is not
  specified: replicated instead of bilinear gives 6.5 codes on Wimbledon instead of 18.3.
- Two of the five cuts (Glastonbury, Champions League) reach the 3079 clamp in every scene, so
  the L1 max evidence comes from three cuts. 18 codes of L1 max lies below the smallest WS7 point
  (+75 codes).
- Hypothesis, not tested: the PQ path replicates chroma over the quad too (`frame.rs`, the non-HLG
  branch). Its matrix is linear, so only colour edges differ, but saturated small highlights may
  contribute to the clean-source over-read on the MEL cuts (WS1).

Where: this file; [`HLG_COMPOSER.md`](HLG_COMPOSER.md) §9

### 2026-10-05: WS8 item 5 done; findings for P9, WS1, E7

Two deliveries (2026-10-04 and 2026-10-05) filled the per-format gaps. All cuts are stream copies
of about 60 s, checked on arrival with MediaInfo, `dovi_tool` and `hdr10plus_tool`, and remuxed
with mkvmerge (the containers carried the statistics tags of the full source). Each new PQ title
also gave two holdout cuts; 29 cuts are now held out, unanalyzed.

| Format | Title | What it adds |
|---|---|---|
| HDR10+ | Deadloch S01E01 (Amazon WEB-DL) | Profile B, 1000-nit master, two cuts (day, night) |
| HDR10+ | The Shining (disc) | DV MEL + HDR10+ Profile B, 4000-nit master; retail L1 |
| HDR10+ | Alien (disc) | Profile A with MaxSCL 0 on every frame |
| HDR10+ | Alita: Battle Angel (disc) | DV MEL + HDR10+ Profile A on one disc: the same-master pair; retail L1 |
| HLG | Wimbledon 2024 (iPlayer) | live sport, 50p, HLG only as the alternative transfer |
| HLG | Glastonbury 2025 (iPlayer) | concert, stage strobes |
| HLG | The Green Planet (iPlayer) | nature, saturated highlights |
| HLG | Champions League (broadcast capture) | 50p, starts at an open-GOP CRA (3036 pictures, 3033 decoded) |
| HDR10 / MEL | Joker: Folie à Deux (disc) | MEL, 1000-nit master; starts at a CRA with 2 RASL pictures |
| HDR10 / MEL | Skyfall (disc) | MEL with per-shot L1 (32 and 11 distinct values), no MaxCLL |
| HDR10 | Exodus: Gods and Kings (disc) | 1100-nit master, no MaxCLL |
| HDR10 | Star Trek (2009, disc) | 1000-nit master, no MaxCLL/MaxFALL |
| DV 8.1 | Inside Out 2 (Disney+) | animation; RPU shot list kept, static L1 not used |
| HDR10 | The Revenant ("Open Matte" hybrid) | bright snow; injected RPU and HDR10+ not used |

Not usable as references: The Revenant's RPU states a 0.0001/1000-nit master against 0.005/4000 in
its own L6 and the HDR10 base, and marks one shot in 60 s. Inside Out 2's L1 max is 2467 to 2471 on
all 21 shots. The Shining's two formats are not proven to come from one master; Alita's are.

First scores with the default estimator (per-shot peak against retail L1, bias in 12-bit codes):
Alita +162.3 (day) and +147.6 (night), Skyfall +88.4 and +161.8, The Shining +25.6 (night) and
−106.3 (day). Alita is digital and largely computer-generated, so the over-read on clean MEL
sources is not a grain effect (WS1).

HDR10+ Profile A (Alien, Alita) carries MaxSCL 0 on every frame, with the percentile distribution
and the average present (P9).

Before sidecar v5 (#26) every analyzer cut on the Joker cut sat exactly 2 frames before the
authored one (10 of 10) and the L1 comparison stopped on 1446 against 1448 frames; it is to be
rescored with a v5 build (E7).

Scene detection against the RPU and HDR10+ shot lists: Deadloch 13/13 and 20/21, Alita 15/17 and
17/17, Skyfall 27/34 and 10/10, Inside Out 2 20/20, Alien 12/18, The Shining 2/7 (day). Shot lists
made by the acquisition agent (HLG, plain HDR10) are unchecked; two of them (the football cut, the
Red Sea cut) list 2 cuts where the analyzer finds 8 and 25.

Where: this file

### 2026-10-05: WS8, P9, P8, coverage of real material

The development tier was reviewed per input format. Results:
- HDR10: 8 cuts plus 9 held out, from two titles, all mastered at 0.005 / 4000 nits, with shot
  lists but no authored L1.
- HDR10+: one cut (11 scenes).
- HLG: one drama cut, with no shot list or reference.
- Synthetic and open-content pairs: 7 entries.
- The only real-content L1 reference comes from the Dolby Vision titles (Profile 7 FEL and MEL),
  whose base layers are HDR10.

P9's gate (scored on the development tier) cannot be met with one HDR10+ cut, so HDR10+ material
now comes before P9. HLG material goes with the P8 playback test. The acquisition order is WS8
item 5.

Where: this file

### 2026-10-04: E7, open-GOP cuts

A dev-tier HDR10 cut failed `--verify` with 1443 measured frames against 1445 in the video.

**Cause.** The cut starts at a CRA picture (NAL type 21), followed by a complete RASL_R (9) and a
RASL_N (8) picture. FFmpeg skips both ("Skipping invalid undecodable NALU"). `dovi_tool` 2.3.4
`inject-rpu` assigns `rpus[presentation_number]` (`rpu_injector.rs`). `hevc_parser` sorts each GOP
by POC, so the two RASL pictures come first, and missing entries repeat the last RPU.

**Measurement.**
- Took 60 frames of the cut and an RPU with a distinct L1 max per frame.
- Matched the RPU bytes of each access unit in decode order, and mapped access units to displayed
  frames through the decoder's packet positions.
- Result: CRA→RPU 2, RASL_R→0, RASL_N→1. Displayed frame *k* carried RPU *k* + 2, so every scene's
  L1 was shown two frames early.

**Fix.**
- The analyzer counts the RASL pictures of the first IRAP from the packets' NAL types. It requires
  `decoded + leading == pictures` (packets that carry a slice; an end-of-sequence packet is not
  one) and errors on any other loss.
- Sidecar v5 records both numbers.
- `mkvdovi` shifts the shots and makes the RPU one entry per picture. `--verify` compares in stream
  frames.
- A measured RPU that `inject-rpu` reports as mismatched is refused.

**Results.**
- The cut now passes `--verify`. It reports 2 leading pictures and 1443 measured frames, and its
  MKV statistics tags are stale: MediaInfo reports the full film's 235152 frames.
- A new integration test cuts a synthetic open-GOP clip with `mkvmerge --split`, which leaves 3
  RASL pictures. It checks the displayed-frame-to-L1 association without `dovi_tool`'s parser. A
  second test checks that a stream starting after its CRA is refused and that its source is kept.

Where: [#26](https://github.com/tinof/hdr-analyze/pull/26)

### 2026-10-04: P10, E10

P10 steps 1 and 2. Profile 8.1 `extra.json` passes `source_min_pq` / `source_max_pq` as the PQ codes
of the mastering minimum and peak (`dolby_vision::utils::nits_to_pq_12_bit`, the crate's conversion
for a Dolby CM XML). Checked on `dovi_tool` 2.3.4: with the keys, a 0.05 / 600-nit master is
written as 189 / 2851; without them the lookup writes 0 / 3079. Standard masters (min 0.0001 or
0.005 nits; peak 1000, 2000, 4000 or 10000 nits) and the defaults give the same values as the
lookup, which a unit test checks against the crate's `source_meta_from_l6`. Profile 8.4 keeps
62 / 3079. `--verify` parses a generated RPU in-process. It checks the source range on every frame,
and checks that every frame of every sidecar scene carries the measured L1 after the generator's
clamp (`ExtMetadataBlockLevel1::from_stats_cm_version` with CM v2.9). It reports per field how many
scenes were clamped and the largest change, and counts scenes whose L1 max lies above
`source_max_pq`. E10: the generator converts with ×4095 like the analyzer; the retail-RPU check
against the ×4096 of ETSI GS CCM 001 is still open.

Where: [#25](https://github.com/tinof/hdr-analyze/pull/25)

### 2026-10-03: FEL (replaces F1, F2, R1)

Profile 7 FEL compositor and its re-encode removed; FEL inputs are refused with a pointer to the
plan. Measured against the reconstruction in ETSI GS CCM 001 on real base-layer pixels: seven of
eight Profile 7 FEL test cuts use order-3 MMR chroma on every frame, and there the composed chroma
missed the specified prediction by a mean of 69 to 534 10-bit codes (mostly clipped to 0 or 1023),
while the specified prediction stays within 0.2 to 2.8 codes of the base layer. Pivots were used as
absolute values although they are delta-coded, the polynomial constant and the MMR constant and
cross terms were scaled wrongly, and the unit tests encoded the same convention. One cut with
identity mapping was unaffected.

Where: [`docs/FEL_PLAN.md`](FEL_PLAN.md)

### 2026-10-03: P8–P11, E8–E10, WS7, WS8; P0, P1, P7, WS1, WS2, WS4, E4

Review of all conversion paths against public specifications, the generator's code and output, and
the retail RPUs of the test cuts. Priorities reordered: defects that make delivered output wrong for
every file of an input type first, then evaluation in displayed-picture units, then measured
improvements, then research. New items: HLG composer tint, HDR10+ L1 average, generator clamps and
source range, histogram percentile reader, `--mdfix` and authored trims, display-mapping simulator,
test-material fixes. Statements that the measured L1 minimum is delivered were corrected.

Where: this roadmap; [`docs/CM_ANALYZE_PARITY.md`](CM_ANALYZE_PARITY.md)

### 2026-10-02: WS1, WS2

Robust peak estimator replaced by a rule on the shape of the histogram top (centre and width of the
top population, grain variance removed from the width, correction limited to 5.2 sigma; flat tops
and detached groups kept; aware of the 10-bit code grid). Same kernel statistics, CPU and CUDA
identical, default unchanged. Flat highlights and flashes far above the picture: 0 codes lost on 12
synthetic segments (old rule: 14 to 246). Three clean/grain pairs against the clean raw maximum:
bias +102.7 → +23.4, +41.0 → +17.0, +83.3 → +50.5; mean absolute error 108 → 60, 41 → 19, 85 → 71.
Grainy retail cut against embedded L1: +76.1 → +54.4. Not met: one to three pixel highlights near
the grain are lowered by up to 5.2 sigma, up to 27% of grainy frames read below the clean twin,
clean content moves 3 to 21 codes per frame, in-shot variation is 10% above `max`, three cuts with
embedded L1 move further below it. Shot aggregation unchanged. Stays opt-in.

Where: [#22](https://github.com/tinof/hdr-analyze/pull/22)

### 2026-10-02: WS1

`--peak-estimator robust` runs in the CUDA kernel with output identical to the CPU (kernel fills the
cross-quad difference histogram; CPU max-RGB mix and histogram binning moved to the kernel's f32
arithmetic). No algorithm change. A real-content run now takes the same time as the default
estimator, so estimator candidates can be scored in minutes. First scores of the unchanged
estimator: clean/grain pair bias +102.7 → −1.1 codes per frame, but the largest error grows (251 →
333) and shot-to-shot spikes get larger; one grainy retail cut +76.1 → +64.0 against its embedded
L1.

Where: [#21](https://github.com/tinof/hdr-analyze/pull/21)

### 2026-10-02: WS2, E1

Scene detection rebuilt: cuts chosen after analysis from a flash-tolerant score and the local
frame-to-frame level, strongest candidate first. Authored shot lists of ten real-content cuts: 142
of 168 cuts matched with 13 extra (before: 91 matched, 228 extra). The fixed threshold was saturated
by grain on about half of all frames; picture type played no role. Open: pictures that change
completely on every frame. The CI clip now has unequal shot lengths and a constructed scene
reference.

Where: [#20](https://github.com/tinof/hdr-analyze/pull/20)

### 2026-10-01: WS1, WS2

Measurement study for the grain-robust peak started: how isolated the raw peak is on the available
clips, spatial-support and temporal candidates, CUDA feasibility. Blocker for promotion: the two
grainy titles and their `cm_analyze` v2 output from [VALIDATION.md §7](VALIDATION.md) are not on the
development host.

Where: in progress

### 2026-10-01: WS2

Scene averages from unfiltered frame means (sidecar version 4). `mkvdovi` regenerates a stale RPU on
resume.

Where: [#18](https://github.com/tinof/hdr-analyze/pull/18)

### 2026-10-01: P0, WS6

Final RPU checked against the sidecar on real HDR10 and HLG clips; 0.5.1 final-RPU baselines
captured for five clips.

Where: [#17](https://github.com/tinof/hdr-analyze/pull/17)

### 2026-10-01: E1, WS0

`l1_diff` limits, L1 regression gate in CI, CPU/CUDA parity check, final-RPU baseline script. The
gate's first CI run exposed a lossy test-clip encode on newer FFmpeg; fixed.

Where: [#17](https://github.com/tinof/hdr-analyze/pull/17)

## Item history moved from ROADMAP.md on 2026-10-29

Closed history that sat inside `ROADMAP.md` until roadmap step E18.1 (hot-file budget): the old
Status lines, notes on finished steps, dated measurements and orders whose steps are closed.
Verbatim, apart from relative links rewritten for this directory. Each item's new Status in
`ROADMAP.md` points here.

### Priorities (from ROADMAP.md)

- **Landed before this order:** dependable HDR10/HDR10+ → Profile 8.1 with source-derived L1, L5,
  provenance, completeness checks and the input contract (P0, P1, P3, P7, E6, E7; code 2026-09-15;
  source retention reviewed and the default, delete a non-DV source after success, **kept by
  decision**); regression gates (E1, WS0; 2026-10-01); unbiased scene averages (WS2; 2026-10-01).
  The final-RPU regression corpus and the written Shield/TV playback procedure (WS6) grow alongside
  items 1 to 3, which each need a playback check.

- Priority openings as they read until 2026-10-29 (priority 1 then named the closed WS6.5 and
  WS6.6; priority 11 had no E18). Priority 1, first line:
1. **HLG → Profile 8.4 composer** (P8, WS6.9, WS6.5, WS6.6). `--hlg-composer bt2100` and the input refusal landed

  Priority 11:
11. **Engineering backlog** (E13, E14, E12, E1, E2, E3, E6, E11, E17, P3, P5, WS0, WS6): the
    remaining E13 PRs (E13.6–E13.21), the E14 test audit, CUDA release binaries (E12.1, after
    v0.7.0), CI and corpus gates (E1, WS0, WS6.1), crop and L5 per scene (E2, P3), debug options,
    provenance, open-GOP scoring and the HDR10+ extract fallback (E3, E6, E11, P5), `--verify`
    checks for authored CM v4.0 blocks (E17). Ranked below 1–10; added
    2026-10-18 so `/ship:roadmap-next` can reach them (owner). Gate: per item.

### P1: CPU analysis default (from ROADMAP.md)

- **Status:** Partial. Source-honest generation is the default. CUDA is the main pipeline;
  `accurate` (downscale 1, sample-rate 1) is the only parity-checked measurement. On CUDA,
  `balanced`/`fast` sample with a stride and the CPU resizes, so those presets differ by backend and
  no gate covers them ([`docs/CUDA_PIPELINE.md`](CUDA_PIPELINE.md)). They also save no time on
  CUDA, where the run is NVDEC-bound, and they lose the measured MaxCLL (`fast` also MaxFALL).

### P3: L5 from the crop (from ROADMAP.md)

- **Status:** Core complete. L5 offsets come from the committed full-resolution crop (sidecar v2);
  sampled source L5 keeps precedence for Dolby Vision inputs.

### P8: HLG → Profile 8.4 composer (from ROADMAP.md)

- **Status:** Core complete; default bt2100; playback confirmed on an LG OLED C9 (2026-10-13).
- `--hlg-composer bt2100` (2026-10-03) is fitted to the BT.2100 / BT.2408 1000-nit HLG-to-PQ
  conversion and keeps neutrals neutral; the HLG colour input contract is enforced. Design and
  measurements: [`docs/HLG_COMPOSER.md`](HLG_COMPOSER.md). The preset it replaces tints
  neutrals (75% grey ΔE_ITP 6.8, up to 10.3 near black) and decodes nominal white to about
  1150 nits.

### P9: HDR10+ → Profile 8.1 L1 (from ROADMAP.md)

- **Status:** Partial; step 0 (frame alignment) done 2026-10-08; scene list chosen 2026-10-13; the
  hybrid flag done 2026-10-14 (opt-in); peak parity done 2026-10-14.
- `dovi_tool generate --hdr10plus-json` takes L1 from the first frame of each HDR10+ scene
  (minimum 0, average rounded to whole nits, no measured crop). On the HDR10+ test cut the average
  reads 156 to 505 codes above the analyzer's mean; the cause is not separated.
- **Prerequisite met (2026-10-05):** four HDR10+ titles from two studios and one streamer
  (WS8 item 5). Alita: Battle Angel carries Dolby Vision MEL and HDR10+ on the same disc, so its
  retail L1 can score an HDR10+-derived L1 frame by frame.

### P10: measured against delivered (from ROADMAP.md)

- **Status:** Partial. Steps 1 and 2 landed 2026-10-04.

### P12: `--mdfix` ignores the source RPU's L6 (from ROADMAP.md)

- **Status:** Open; defect found 2026-10-15, not fixed.

### WS0: L1 scoring tools (from ROADMAP.md)

- **Status:** Core complete. `tools/l1_diff`, synthetic ground-truth tests, embedded-L1
  comparison and licensed `cm_analyze` scoring have shipped. `l1_diff` takes limits
  (`--max-peak-bias`, `--max-peak-error` and the same for minimum and max-RGB average) and exits
  nonzero on a breach; CI runs it on a generated six-shot PQ and HLG clip against committed
  references.

### WS2: shots and scene averages (from ROADMAP.md)

- **Status:** Partial. The shot maximum is the maximum of its frame peaks. Scene averages are
  unbiased since sidecar v4 ([VALIDATION.md §9](VALIDATION.md)); the `cm_analyze` v2 average
  comparison has not been repeated for v4. Cuts are chosen after analysis (2026-10-02). Retail RPUs
  change L1 only at shot starts, so shot-constant L1 is kept.

### WS5: CM metadata XML export (from ROADMAP.md)

- **Status:** Deferred; conditional. Worthwhile only if the external Profile 5 authoring route (R2)
  is chosen.

### WS6: final-RPU corpus and playback procedure (from ROADMAP.md)

- **Status:** Open. WS6.3 and WS6.4 closed (PR #66), WS6.8 closed (PR #78), WS6.5 and WS6.6 closed
  (PR #80; the `code / 1023` question is answered for the C9). The slope ladder was
  built and handed off on 2026-10-18 (8 files; the [log](ROADMAP_LOG.md) has the design and
  checks). Viewed on the C9 on 2026-10-21 (WS6.4):
  outcome "anything else" in the pre-registered table, so WS6.5 as written cannot start. The C9
  follows the curve's shape at every slope up to 20.46, but the neutral moves to higher BL
  chroma codes as the slope grows (about +2.5 codes at gain 2.5, +5–6.5 at gain 5, more than
  +12 at gain 10), independent of the constant and the term size. A follow-up probe that
  measures this shift comes before any `code / 1023` canary ([log](ROADMAP_LOG.md)
  2026-10-21). The probe is WS6.8 (build) and WS6.9 (viewing or measurement), owner 2026-10-22.
  WS6.8 was built and handed off on 2026-10-27 ([log](ROADMAP_LOG.md)): metered with the
  owner's i1Display Pro (owner decision), 13 files (gain-0 reference; arm A centre 912 at gains 0.25–10; arm B centre 160 at
  gains 0.25–2.5; control), 15 runs in about 40 minutes, picture mode Dolby Vision Cinema. The
  pre-registered analysis passed nine synthetic devices and the libplacebo check (outcome H1023:
  every Cb and Cr crossing within 0.03 code of `code / 1023` against a 0.1-code gate; both arm
  intercepts within 0.003 code). Design and checks: `~/mkvdovi-work/ws6-neutral-probe-2026-10-27/`
  (`PREREG.md`, `run.sh`, `render/analysis.txt`); method in [`docs/PLAYBACK.md`](PLAYBACK.md)
  "Metered tests". The owner then chose to read WS6.9 by eye (2026-10-29); every metered test
  moved to a separate later list. Viewed by eye on 2026-10-29 in two passes (Plex on the
  Shield, Dolby Vision Cinema, badge on every file): no large shift at codes 912 and 160 (pass 1,
  without hints: at gain 10 grey within about ±2 codes of the centre, where the WS6.4 law
  predicts +12), so the WS6.4 shift belongs to the codes near 944 (at 944, gain 5 puts grey at
  ≥ 950.5 and gain 10 shows no grey in 928–960). Pre-registered decision on pass 1 alone:
  undecided by eye, and WS6.9's gate (±0.5 code per gain) is not met (pass 1 reaches ±0.5 only at
  gains 1 and 2.5 on arm A, ±2 elsewhere). The pass-2 fine readings repeat the same patch
  positions across gains and arms after a guide hint, so they carry no sub-code conclusion.
  WS6.9 stays open as the metered run. Evidence:
  `~/mkvdovi-work/ws6-neutral-eye-2026-10-29/` (`RESULT.md`, `PREREG.md`, `answers_pass*.json`).
  WS6.5 and WS6.6 (2026-10-29): a blind forced-choice canary at code 912 (v2; an Opus skeptic
  replaced v1 before any viewing), seven pages at gains 5, 10 and −10 with real-RPU-range
  coefficients, mirrored pages, a gain-0 page and a texture catch. Every decisive answer (24 of
  24) fell on the `code / 1023` side and matched libplacebo, with no side or tint bias.
  Pre-registered decision: `code / 1023` holds, the bt2100 fit stays; gate (3) is met for the C9.
  Evidence: `~/mkvdovi-work/ws6-canary-2026-10-29/` (`RESULT.md`, `PREREG.md`, `answers.json`,
  `score.txt`, `render/check.txt`).
- The `code / 1023` question below: the first canary gave no verdict (2026-10-17, below); next, a
  canary within the coefficient range real RPUs use, preceded by a slope ladder that shows how
  steep a chroma curve the C9 still follows. Claude builds each, checks it in libplacebo and hands
  the files to the owner (owner decision 2026-10-17); the canary is designed from what the ladder
  showed, so build and viewing alternate (WS6.3 to WS6.6). The ladder showed a gain-dependent
  neutral shift, so the neutral-finder probe (WS6.8, WS6.9) comes before the canary.
- **First canary (2026-10-17): no verdict.** On the C9 (Plex on the Shield, Dolby Vision Cinema
  Home, DV badge on all three files) both steep canaries (chroma coefficients 3.73 on u, u², u³
  and a constant of about −9.3) showed the same uniform green on all seven patches, where either
  normalization predicts a green-to-magenta row with one grey patch; the bt2100 control showed
  the predicted purple. So the TV applies these composers but does not follow the steep curve:
  its composed chroma comes out flat and low, as if clamped. This is the guide's "anything else"
  row. Not recorded: TV firmware, room light. Reread 2026-10-21 (WS6.4): not a slope limit; the
  C9 follows steep curves, but its neutral moves with the gain.
- **P8 result (2026-10-13):** an LG OLED C9 applies the 8.4 composer in the RPU (canary method in
  [log](ROADMAP_LOG.md)). Not recorded for that test: firmware, picture mode, HDMI path. The
  preset's grey tint looked yellow on the C9, where the libplacebo SDR render predicted lavender
  (mid greys) and olive (dark greys).

### WS7: evaluation in displayed-picture units (from ROADMAP.md)

- **Status:** Open.

### FEL: Profile 7 FEL (from ROADMAP.md)

- **Status:** Deferred; placeholder, on hold by the owner (2026-10-13). The BL+EL compositor and
  its re-encode were removed on 2026-10-03 because the composed picture did not match ETSI GS CCM
  001. `mkvdovi` refuses Profile 7 FEL inputs, keeps the source and continues with the next file.
- FEL_PLAN gate 3 (does the player apply a non-identity 8.1 mapping) is partly answered on the
  local F2 track: clip 1 (2026-10-07, Plex on the Shield → C9) showed a non-identity 8.1 luma
  mapping applied. The chroma MMR and L1 clips (F2 clips 3 and 4) stay held with the rest of FEL.
  A fixed-pixel 8.1 chroma canary like the P8 one needs new code: `tools/fit_hlg_composer
  canary-rpu` accepts only `bt2100` Profile 8.4 RPUs.

### E1: regression gates (from ROADMAP.md)

- **Status:** Core complete. `tools/l1_diff` runs in CI (`scripts/ci/l1-regression-gate.sh`,
  references in `tools/l1_diff/corpus`); `scripts/cuda-parity.sh` checks CPU against CUDA on a GPU
  host; `scripts/rpu-baseline.sh` captures and compares final RPUs. Synthetic accuracy runs in
  workspace CI. Since 2026-10-06 the CI lint job runs clippy on the analyzer with `--features cuda`
  (no GPU or toolkit; first hosted run passed on #31).
- Step 1, expand the corpus (feeds WS6), is the same work with the same gate as WS0.1 and is
  tracked there.

### E2: crop detection (from ROADMAP.md)

- **Status:** Partial. Seven-position crop probing, low-signal rejection, modal voting and
  variable-AR union shipped in PR [#4](https://github.com/tinof/hdr-analyze/pull/4), closing issue
  [#3](https://github.com/tinof/hdr-analyze/issues/3).

### E3: `mkvdovi` debug options (from ROADMAP.md)

- **Status:** Open.

### E4: second scene signal (from ROADMAP.md)

- **Status:** Open. `--scene-metric hybrid` is a histogram-only placeholder. Missed cuts on
  whole-picture motion (WS2) need a signal that explains motion; both candidates are sensitive to
  flashes, exposure changes and low texture. Full optical-flow fusion stays deferred.

### E5: hardware decode contexts (from ROADMAP.md)

- **Status:** Deferred. Add proper VAAPI and VideoToolbox decode device contexts and hardware-frame
  transfer.

### E7: completeness (from ROADMAP.md)

- **Status:** Partial. `--verify` fails when the RPU frame count differs from the muxed video track
  or the L1 sidecar, and warns when output and input frame counts differ.
- Since 2026-10-04 the analyzer accounts for every picture of the stream, so measured L1 lines up
  with the picture. It counts the undecodable RASL pictures at the start of an open-GOP cut, and
  any other loss is an error. A measured RPU whose length differs from the video is refused at
  inject.

### E8: histogram percentile reader (from ROADMAP.md)

- **Status:** Open. The 256-bin luma histogram is split into 64 bins below PQ(100 nits) and 192
  above, but `compute_histogram_percentile_pq` and `find_highlight_knee_nits`
  (`hdr_analyzer_mvp/src/analysis/histogram.rs`) convert a bin index back with bin/255, so a
  1000-nit value reads as about 305 nits. It reaches the output only with
  `--peak-source histogram99/histogram999` or `--peak-domain luma` with a non-conservative
  optimizer profile.

### E9: `--pre-denoise` values (from ROADMAP.md)

- **Status:** Open. `--pre-denoise` accepts any string and its help text names `nlmeans`, but only
  `median3` is implemented; every other value silently does nothing and is still written into the
  sidecar provenance.

### E11: `l1_diff` and open-GOP cuts (from ROADMAP.md)

- **Status:** Core complete 2026-10-06 (`CHANGELOG.md` `[0.6.0]`). `tools/l1_diff` shifts our
  frames by `source.leading_skipped_frames` (sidecar v5) when the reference covers the stream
  frames, re-bases `--per-shot` and `--scenes`, and labels `--export-reference` rows with stream
  frames. Any other count difference is still refused; no measurements are invented for the skipped
  pictures. Evidence: [`docs/ROADMAP_LOG.md`](ROADMAP_LOG.md) (2026-10-06).

### E12: CUDA release binaries (from ROADMAP.md)

- **Status:** Open. `release.yml` builds without `--features cuda`, so release users never get GPU
  analysis, and `auto` resolves to CPU `balanced` even on an NVIDIA host.

### E13: module size refactor (from ROADMAP.md)

- **Status:** Partial; step 2 (safety net) done 2026-10-07; step 3 (mkvdovi split) done 2026-10-07,
  evidence in the PR body and `~/mkvdovi-work/rpu-baseline/e13-step3-281b927/proof/`; step 4
  (`convert_file` by phase) done 2026-10-13, evidence in
  `~/mkvdovi-work/rpu-baseline/e13-step4-d7c080d/`; step 5 (analyzer split) done 2026-10-17
  (#59, efbb948), evidence in `~/mkvdovi-work/rpu-baseline/e13-step5/`. No
  production file is over the 800-line limit in CLAUDE.md ("Module size") any more; E13.11 done
  2026-10-29 (PR #79); E13.6–E13.10 and E13.12–E13.21 open. Since E13.11 the limits are in `.claude/workflow.md` "## Size limits" (ship plugin 1.5.0):
  `clippy::too_many_lines` at 150 fails the gate, and each function over it carries an
  `#[expect(…, reason = "E13.<n>: split by phase")]` naming its step below.
- **Steps, each its own PR:** (1) this item; (2) safety net: CUDA gate paths accept module
  directories, the module-size rule and Stop-hook note, final-RPU baselines, characterization tests
  for the untested high-risk mkvdovi paths (source deletion, format detection, static L6, the whole
  `extra.json`); (3) mkvdovi: inline tests to `tests.rs`, then pure-move splits of `metadata.rs`
  and `pipeline.rs`, before P9 step 0, which works in both files; (4) split `convert_file` by
  phase, before the P9 hybrid flag; (5) analyzer: inline tests to `tests.rs`, pure-move splits of
  `pipeline.rs`, `analysis/gpu.rs` and `analysis/frame.rs` (the peak estimators and grain
  statistics are the candidate submodule; `pixel_pq_bin` and the max-RGB mix mirror `kernels.cu`
  operation for operation and move unchanged), before E8 + E9, because E8 moves the default `.bin`,
  edits `frame.rs` itself, and a pure move can only be proved byte-identical before it. `tools/l1_diff` stays as it is while the
  local `feat/dev-corpus` branch depends on it.
- Step 6 (split the long functions by phase, each a behaviour-neutral PR, not a move) is split
  into one step per PR: E13.6 keeps the number; the chore PR, the function that waits for E8.1 and
  the other two functions took the next free numbers (2026-10-17, step format).
- **Found by the step 2 tests:** two L6 defects under P6 (priority 4), fixed 2026-10-11.
- E13 Gate, first line as it read until 2026-10-29 (steps 3-5 are done; the rest of the Gate is
  unchanged in `ROADMAP.md`):
- **Gate:** per move (acceptance gate for steps 3-5): fmt, clippy (also `--features cuda`), tests;

### E14: test-suite audit (from ROADMAP.md)

- **Status:** Partial. Rules: [`docs/TESTING.md`](TESTING.md). Step 1 done (#54, CI run
  38753171952, only allowed skips). Step 2 done: 3 of the pilot's tests red on main, nothing new
  found, pipeline wiring missed; the owner dropped a separate test author (2026-10-17): in-session
  tests plus the E14.6 mutation gate stay the rule. Steps 3 and 4 done on main@c74effb for `verify.rs` and the riskiest
  modules only (owner choice): 336 survivors, 0 actual bugs; missing tests in 19 high-risk groups
  (57 mutants), 17 medium (115) and 14 low (43); 121 print-only or equivalent. Step 5: high-risk
  groups done (#55, 0 missed after); medium and low groups open. Step 3 not yet run on 15 mkvdovi
  files (878 mutants) and the analyzer contract files (273; counts from `cargo mutants --list` at
  main@6f92306).
- **Why:** a test that has never been red has not been shown to test anything. Until 2026-10-15
  the PR CI test job installed none of the integration-test tools, so the HLG 8.4, open-GOP, P7
  full-range refusal (`pq_input_contract`), HDR10+ hybrid, synthetic-accuracy and clip tests
  passed as skips (0.00 s on main run 38715765973); only `release.yml` ran them. Mutation testing ran once (E13 step 2: 69 of 75
  `metadata.rs` mutants caught) and was never repeated. A read-only sweep on 2026-10-15
  (`~/mkvdovi-work/test-audit-2026-10-15/smells-*.md`, unverified) lists one-sided decisions
  (`classify_rpu_format`, the `inject_rpu` length refusal, `hlg_bitstream_lacks_transfer`, the
  verifier's accept path), assertions that only check `is_ok()`, and tests that restate the
  production formula.
- **Steps:**
  1. PR CI installs the tools (`.github/actions/setup-test-tools`, shared with `release.yml`) and
     fails on unexpected skips.
  2. P13 pilot: Codex writes the P13 acceptance tests from a behaviour-only spec in a worktree
     without the diagnosis; record whether they assert something an in-session test would not,
     and the cost. Done; dropped as a rule by the owner (2026-10-17).

- E14 order, entry 1, as it read until 2026-10-29 (v0.7.0 shipped 2026-10-18 and E13 step 5
  merged in #59):
  1. After the v0.7.0 release PR (due about 2026-10-21). Steps 3 and 4 (mutation runs, triage)
     are local, in a detached worktree, and need no branch, so they can run at any time. Steps 5
     and 6 are PRs: they open only when no E13 move PR is in flight (the E13 sequencing rule).
     E13 step 5 keeps the first branch-free slot, so E14 PRs go between its move PRs or after it.

### E15: abort-safe RPU parsing (from ROADMAP.md)

- **Status:** Open. `mkvdovi` parses source RPUs in-process with the `dolby_vision` crate in
  `rpu_check::classify_rpu_format` (format detection, before the FEL refusal: the Profile 7 MEL/FEL
  split, and the RPU sniff for inputs MediaInfo does not report as Dolby Vision; Profile 8 is
  classified from the MediaInfo text without a parse; also `inspect`), `analyze_rpu_file`
  (`inspect`) and `sample_rpu_windows` (step 1 of every Dolby Vision conversion, after the FEL
  refusal: L5 offsets, the unreliable-metadata warning and the `--mdfix` notice). The crate
  (3.4.0) calls `unimplemented!` on a polynomial piece with `poly_order_minus1 == 0` and
  `linear_interp_flag` set (`src/rpu/rpu_data_mapping.rs:415`). Under the release profile's
  `panic = "abort"` that ends the process: no `Result` reaches the caller, a multi-file run stops,
  and a Profile 7 FEL input that carries such a piece is never refused cleanly. No such RPU was found on the FEL test cuts; a
  corrupt or unusual stream can carry one ([`docs/FEL_PLAN.md`](FEL_PLAN.md) section 6).
  `verify.rs` parses only RPUs that mkvdovi generated or rewrote with the same crate, whose writer
  panics on that piece, so it is outside this step.

### E18: hot-file budgets (from ROADMAP.md)

- **Status:** Open. `ROADMAP.md` is 72 KB, read on every `/ship:roadmap-next` and `/ship` run;
  `CLAUDE.md` is sent on every turn.

### E17: `--verify` checks for authored CM v4.0 blocks (from ROADMAP.md)

- **Status:** Open. `--verify` checks that the generated levels exist (L6, L9, L11, L254;
  `verify.rs` `assert_rpu_invariants`), not whether CM v4.0 blocks are consistent. RPUs that
  mkvdovi generates do not trigger these checks. Authored L8 and L10 blocks carried over from Dolby
  Vision inputs can. Prior art: the metadata rules of the CB1 engine of
  CroqueMr/libreelec-x86-DV (`CB1/docs/ALGORITHMS.md:68-72`, `CB1/src/dvbridge_creative.c:177,
  184` at commit 5e63e16; GPL-3.0, the rules only, no code copied).

## Item history moved from ROADMAP.md on 2026-10-26

Closed history that sat inside `ROADMAP.md` until the ship 1.4.0 hot-file rule (the roadmap holds
open work only): the one-line progress-log table, the Done and Fixed notes of each item, and
"Checked and kept". Verbatim, apart from relative links rewritten for this directory and "this file"
in three table rows, which now links `ROADMAP.md`.

### Progress-log table (from ROADMAP.md)

Newest first. One line per step that changed the state of a roadmap item. The full text is in
this log; details are in the pull request and in
[`CHANGELOG.md`](../CHANGELOG.md).

| Date | Step | Items | Where |
|------|------|-------|-------|
| 2026-10-23 | E16.2: `RpuBuilder::new` refuses every value a later write would (L2 count, L5, L6, L9, L11, 8.1 source range; plus an empty or inverted range) as `Error::OutOfRange`, with a backstop write; `Error::code`, `Level6::clamped`; docs on `panic = "abort"`, L3/L254 and HDR10+ seeks (NuvioTV fork review); RPU bytes unchanged; E16 closed. | E16 | [#68](https://github.com/tinof/hdr-analyze/pull/68) |
| 2026-10-22 | E16.1: `dovi_rpu_builder`, in-process RPU builders for the NuvioTV fork (DV2.1): 8.1 and 8.4 (preset, bt2100, canary), HDR10+ → L1, static 8.4 (avg 1283, owner); `mkvdovi` RPUs identical to 0.7.0 on all nine baselines; builders = `dovi_tool` 2.3.4 on every fixture and 64/64 HDR10+ corpus runs; E16 closed. | E16 | [#67](https://github.com/tinof/hdr-analyze/pull/67) |
| 2026-10-22 | WS6.3 slope ladder built and handed off (2026-10-18); WS6.4 viewed on the C9 (2026-10-21): shape followed up to slope 20.46, neutral moves with gain, outcome "anything else". Neutral-finder probe WS6.8/WS6.9 added; WS6.9 may answer the `code / 1023` question (owner). | WS6 | [#66](https://github.com/tinof/hdr-analyze/pull/66) |
| 2026-10-20 | AetherEngine's FEL playback read against FEL_PLAN: FEL_PLAN gains prior art and an EL siting table; E15 (abort-safe RPU parsing) added. | FEL, E15 | [#65](https://github.com/tinof/hdr-analyze/pull/65) |
| 2026-10-18 | v0.7.0 released (#63): P7, P9, P11, P13; no rc. CUDA parity PASS and all nine RPUs byte-identical to 0.6.0 before the tag (only the P11 notice lines differ in the `--mdfix` logs). P12.1 moves to the next patch; P9.3 and E12.1 can start. | P7, P9, P11, P13 | [v0.7.0](https://github.com/tinof/hdr-analyze/releases/tag/v0.7.0) |
| 2026-10-17 | C9 viewings: P10 step 4 closed (blind A/B, no difference, `ms_weight` 2048 kept); first WS6 `code / 1023` canary no verdict (uniform green, slope ladder next); WS6 (2) playback procedure written ([`docs/PLAYBACK.md`](PLAYBACK.md)) and corrected. | P10, WS6 | `docs/owner-decisions-2026-10-17` |
| 2026-10-17 | P9 holdout scoring: the pre-registered rule passes on the four holdout cuts (average clamped MAE 276.6 → 33.8 above the floor, 315.9 → 25.2 over all frames; max equal; min 5.98 → 4.91); the owner flips the default after v0.7.0. P6 check list drafted, five picked; WS6 canary and P10 `ms_weight` A/B built and handed off. | P9, P6, WS6, P10 | `docs/owner-decisions-2026-10-17` |
| 2026-10-17 | Owner decisions: P9 holdout rule pre-registered, P13 keeps v29 without L2 (closed), E14 step 2 dropped, no second P8 device, E12 bundles NVRTC, P10 waits for WS7, gates stated for every `TODO(owner)` step. | P3–P6, P8–P10, P13, WS0–WS8, FEL, E1–E7, E10–E12, E14 | `docs/owner-decisions-2026-10-17` |
| 2026-10-17 | E13 step 5: analyzer split, `frame.rs`, `gpu.rs` and `pipeline.rs` into module directories by pure move; 12 optimizer-enabled CPU and CUDA runs byte-identical to main@941489d, CUDA parity PASS. | E13 | [#59](https://github.com/tinof/hdr-analyze/pull/59) |
| 2026-10-15 | E14 step 5, first PR: tests for the 19 high-risk survivor groups (composer, `--verify`, sidecar/RPU/HLG probes, pipeline delivery steps); 0 of the targeted mutants missed. Steps 1, 2 and 3–4 (partial) recorded. | E14 | `test/e14-high-risk` |
| 2026-10-15 | P13: `--cm-version v29` writes a CM v2.9 RPU (L1, L5, L6) and `--verify` checks the requested CM version; CM v4.0 RPUs identical to 0.6.0. | P13 | `fix-p13-cm-v29` |
| 2026-10-15 | P11 notice: `--mdfix` names the authored levels it replaces or drops, from the sampled source RPU windows; r4/r5 `--mdfix` RPUs identical to 0.6.0; two defects found (P12, P13). | P11, P12, P13 | `feat/p11-mdfix-notice` |
| 2026-10-14 | P9 peak parity: under `histogram99`, `max-scl` and `max-scl-luminance` the hybrid max equals `dovi_tool`'s on every non-fallback frame of six cuts (0 mismatches), fallbacks carry the analyzer scene's max, `--boost` equals `histogram99`. | P9 | `docs/p9-peak-parity` |
| 2026-10-14 | P9 hybrid flag: opt-in `--hdr10plus-l1 hybrid` (union pieces, HDR10+ peak, measured average and minimum); default RPUs byte-identical to 0.6.0, Alita pooled clamped MAE 37.58 / 18.91 as pre-registered. | P9 | `feat/p9-hdr10plus-hybrid` |
| 2026-10-14 | P7: mkvdovi refuses PQ input tagged full range before any temp work (HDR10, HDR10+, `--mdfix`), including a full-range stream the container overrides as limited; 9/9 RPU baselines byte-identical to 0.6.0. | P7 | `fix-p7-full-range-pq` |
| 2026-10-13 | E13 step 4: `convert_file` split by phase into `pipeline/{temp_dir,measure,config,deliver}.rs`, `mod.rs` 1037 to 409 lines, 27 new unit tests; all 9 RPU baselines byte-identical to 0.6.0. | E13 | [log](ROADMAP_LOG.md) |
| 2026-10-13 | P9 scene list for the pixel average: pixel average 19 codes from retail L1 (Alita, pooled, clamped) against 338 for today's HDR10+ average; HDR10+ scenes, analyzer cuts and their union within about 1.5 codes; the union carries it by the pre-registered rule. | P9 | [log](ROADMAP_LOG.md) |
| 2026-10-13 | v0.6.0 released (#46): #41 and #43 on top of rc.1; CUDA parity and all ten RPU baselines identical before the tag. | P6, E7, P8 | [v0.6.0](https://github.com/tinof/hdr-analyze/releases/tag/v0.6.0) |
| 2026-10-13 | P8 playback test: on an LG OLED C9 (Plex on the TV and on a Shield) a green canary composer renders green and the preset's grey tint is visible, bt2100 neutral; bt2100 stays the default. | P8, WS6 | [log](ROADMAP_LOG.md) |
| 2026-10-11 | L6 fixes: MaxCLL/MaxFALL read from the stream behind a container 0, `Details.txt` thousands separators, `--verify` warns on L6 0 in a passed-through MEL RPU; r4 MEL default baseline captured. | P6, E7, E13 | `fix-l6-zero-light-levels` |
| 2026-10-08 | P9 step 0: HDR10+ scene starts line up with the picture (offset 0 on six cuts, v5 runs, mkvdovi extraction path); 24% of frames in HDR10+ scenes holding several shots. | P9 | [log](ROADMAP_LOG.md) |
| 2026-10-07 | E13 step 3: pure-move split of mkvdovi `metadata.rs` and `pipeline.rs` into submodules, tests in `tests.rs`; all 8 RPU baselines identical. | E13 | `feat/e13-mkvdovi-split` |
| 2026-10-07 | E13 safety net: 34 characterization tests for mkvdovi (metadata, pipeline, HLG source deletion), CUDA gate on module dirs, final-RPU baselines at main@e6d63ed; no production code changed. | E13 | this branch |
| 2026-10-06 | CUDA as main pipeline: warn on `balanced`/`fast` with GPU, re-analyze coarser sidecars under `accurate`, warn on CPU-analyzed CUDA run; CI lints `cuda`. | P1, E1 | [#31](https://github.com/tinof/hdr-analyze/pull/31) |
| 2026-10-06 | Review with CUDA as the main pipeline: `accurate` is the only parity-checked preset; release binaries and hosted CI never build the `cuda` feature; P1, E1, E2 amended, E12 opened. | P1, E1, E2, E12 | [`ROADMAP.md`](../ROADMAP.md) |
| 2026-10-06 | `l1_diff` lines references up with open-GOP cuts by `leading_skipped_frames`; exports are labelled in stream frames. | E11 | [#30](https://github.com/tinof/hdr-analyze/pull/30) |
| 2026-10-06 | Analyzer measures HLG max-RGB through the spec 4:2:0 decode (`spec-float`); gate passed at 0.000 codes, CPU = CUDA; new sidecar names, older sidecars re-analyzed. | P8 | [#29](https://github.com/tinof/hdr-analyze/pull/29) |
| 2026-10-06 | Spec fixed-point arithmetic measured: `bt2100` is not neutral at `code / 1024` (spread 5.9 codes); the decode change targets the spec structure in `code / 1023` (`spec-float`). | P8, WS6 | [log](ROADMAP_LOG.md) |
| 2026-10-05 | 4:2:0 chroma of the HLG decode measured against the spec composer and libplacebo: the analyzer differs from the spec by up to 18 codes of L1 max per scene; spec decode step opened. | P8 | [log](ROADMAP_LOG.md) |
| 2026-10-05 | Real material per format added: four HDR10+ titles (one same-master DV MEL + HDR10+ pair), four HLG cuts, six HDR10/MEL titles; 29 holdout cuts. | WS8, P9, P8, WS1 | [log](ROADMAP_LOG.md) |
| 2026-10-05 | Coverage of real material per format reviewed; HDR10+ and HLG material comes before P9 and P8 work. | WS8, P9, P8 | [`ROADMAP.md`](../ROADMAP.md) |
| 2026-10-04 | L1 lines up with the picture in open-GOP cuts (RASL leading pictures); sidecar v5. | E7 | [#26](https://github.com/tinof/hdr-analyze/pull/26) |
| 2026-10-04 | 8.1 source range from the mastering display; `--verify` compares delivered with measured L1. | P10, E10 | [#25](https://github.com/tinof/hdr-analyze/pull/25) |
| 2026-10-03 | FEL compositor and re-encode removed; FEL inputs refused. | FEL | [FEL_PLAN](FEL_PLAN.md) |
| 2026-10-03 | Review of all conversion paths; priorities reordered; new items. | P8–P11, E8–E10, WS7, WS8 | [`ROADMAP.md`](../ROADMAP.md) |
| 2026-10-02 | Robust peak estimator reads the shape of the histogram top. | WS1, WS2 | [#22](https://github.com/tinof/hdr-analyze/pull/22) |
| 2026-10-02 | `--peak-estimator robust` in the CUDA kernel, identical to CPU. | WS1 | [#21](https://github.com/tinof/hdr-analyze/pull/21) |
| 2026-10-02 | Scene cuts chosen after analysis; 142 of 168 authored cuts matched. | WS2, E1 | [#20](https://github.com/tinof/hdr-analyze/pull/20) |
| 2026-10-01 | Grain-robust peak measurement study started. | WS1, WS2 | in progress |
| 2026-10-01 | Unfiltered scene averages (sidecar v4); stale RPU regenerated on resume. | WS2 | [#18](https://github.com/tinof/hdr-analyze/pull/18) |
| 2026-10-01 | Final RPU checked against the sidecar; 0.5.1 RPU baselines captured. | P0, WS6 | [#17](https://github.com/tinof/hdr-analyze/pull/17) |
| 2026-10-01 | `l1_diff` limits, L1 gate in CI, CUDA parity check, RPU baseline script. | E1, WS0 | [#17](https://github.com/tinof/hdr-analyze/pull/17) |

### P1: CPU analysis default

- **Done 2026-10-06** (former open items 2–4; evidence: unit tests `coarser_sampling`,
  `rejects_coarser_sidecar`, `analysis_quality_notice`, `gpu_analysis_missing` in
  `mkvdovi/src/pipeline/tests.rs`, e2e test `accurate_reanalyzes_coarser_measurements` in
  `mkvdovi/tests/hlg_profile84.rs`): mkvdovi warns on an explicit `balanced`/`fast` with GPU
  analysis; under `accurate` it re-analyzes a coarser sidecar instead of reusing it; it warns when a
  run that expected GPU analysis comes back with `analysis.gpu: false`.

### P6: source consistency warnings

- Step 1 (the check list) done 2026-10-17 (list in [log](ROADMAP_LOG.md) 2026-10-17).
- Fixed 2026-10-11: a container MaxCLL/MaxFALL of 0 no longer hides the stream's value
  (`track_light_level` reads `MaxCLL_Original`/`MaxFALL_Original`; a non-zero container value
  still wins), and `Details.txt` thousands separators are read (`parse_details_number`).

### P8: HLG → Profile 8.4 composer

- **Done 2026-10-13: playback test.** An LG OLED C9 (Plex on the TV, and Plex on an Nvidia Shield TV Pro) shows a
  canary composer (bt2100 with both chroma MMR constants shifted, `fit_hlg_composer canary-rpu`)
  fully green, with the Dolby Vision badge, on a byte-identical HLG base layer: the display applies
  the composer in the RPU. The preset's tint is visible on greys (the owner saw yellow), bt2100 is
  neutral. bt2100 stays the default. Not covered: devices other than the C9, and the WS6
  `code / 1023` question. Evidence: [log](ROADMAP_LOG.md) 2026-10-13.
- **Done 2026-10-06: spec 4:2:0 decode in the analyzer** (both composers;
  [#29](https://github.com/tinof/hdr-analyze/pull/29)). Max-RGB runs the chroma MMR at chroma resolution on down-sampled
  luma in `code / 1023` f32 (`spec-float`; `code / 1024` leaves `bt2100` 5.9 codes off neutral) and
  upsamples the composed chroma bilinearly at the stream's chroma location; CPU and CUDA identical.
  New sidecar names `dovi84-v3` / `dovi84-bt2100-v1-spec420`; older sidecars are re-analyzed, and
  mkvdovi refuses an analyzer whose `--help` does not name the mapping. Gate
  (`scripts/validate_hlg_chroma_siting.sh --gate`): 0.000 codes on the synthetic patterns and the
  five cuts. Scene L1 max moves by up to 19 codes on the two cuts compared. Evidence: [log](ROADMAP_LOG.md) 2026-10-06.

### P9: HDR10+ → Profile 8.1 L1

- **Done 2026-10-17: step 1, holdout scoring.** The pre-registered rule passes on every clause
  (four holdout cuts, 0 fallbacks, all eight runs `--verify` passed). The minimum passes only
  pooled: hybrid is worse on Alita (retail 0) and better on The Shining (retail 12). Evidence:
  `~/mkvdovi-work/p9-holdout-2026-10-17/` ([log](ROADMAP_LOG.md) 2026-10-17).
- **Done 2026-10-08: step 0, HDR10+ scene boundaries against the picture.** HDR10+ frame n is
  picture frame n: offset 0 on all six multi-scene HDR10+ cuts (five by the scan, one by
  corroboration), no confirmed off-by-one (Alien 298 ambiguous), v5 runs and mkvdovi's extraction path
  ([log](ROADMAP_LOG.md) 2026-10-08). The scene list is not a shot
  list: 24% of the frames sit in HDR10+ scenes holding more than one shot (Alita, The Shining), and
  some HDR10+ starts split a shot (Alien).
- **Done 2026-10-13: which scene list carries the pixel average.** The union of HDR10+ starts and
  the analyzer's cuts, by the pre-registered rule; the HDR10+ scenes, the analyzer's cuts and the
  union score within about 1.5 codes of each other (pooled clamped MAE above the floor 38.3 / 36.8 /
  37.6), and the analyzer's cuts are the numerical best. The gain is the measured average itself:
  pooled clamped MAE over all frames 18.9 codes against 338.4 for today's HDR10+ path, which writes
  1229 where retail sits at the 819 floor. The 18.9 holds after the generator's 819 floor; raw, the
  measured average is 147.6 codes off over all frames (about 259 below on floor frames). Two cuts from one title; peak and minimum not
  evaluated ([log](ROADMAP_LOG.md) 2026-10-13).
- **Done 2026-10-14: the hybrid flag.** `--hdr10plus-l1 hybrid` (opt-in, default unchanged):
  union pieces, HDR10+ peak (`--peak-source`, whole nits like `dovi_tool`) with a reported fallback
  to the analyzer scene peak, measured average and minimum. Default path 9/9 RPUs byte-identical to
  0.6.0; the four HDR10+-only cuts (h1, h5) convert with `--verify` passing and 0 fallbacks. On
  DV-free remuxes of the Alita and The Shining cuts (`accurate`): 0 L1 mismatches against the
  pre-registered rule, max equal to `dovi_tool`'s HDR10+ path on every frame, Alita pooled clamped
  MAE of the average 37.58 above floor / 18.91 all frames (pre-registered 37.6 / 18.9). Evidence:
  `~/mkvdovi-work/p9-hybrid-2026-10-14/` ([log](ROADMAP_LOG.md) 2026-10-14).
- **Done 2026-10-14: peak parity for the other `--peak-source` values.** `histogram99`, `max-scl`
  and `max-scl-luminance`: the hybrid max equals `dovi_tool`'s on every non-fallback frame of six
  cuts; fallbacks (all Profile A pieces under `max-scl*`) carry the analyzer scene's max; `--boost`
  equals `histogram99`. Evidence: `~/mkvdovi-work/p9-peak-parity-2026-10-14/`
  ([log](ROADMAP_LOG.md) 2026-10-14). The unit test `hdr10plus_peak_sources_follow_dovi_tool`
  pins the mirror, not parity: re-run that evidence's `run.sh` after a `dovi_tool` bump.

### P10: measured against delivered

- **Done:**
  - (1) Profile 8.1 RPUs carry `source_min_pq` / `source_max_pq` converted from the mastering
    display, instead of the generator's L6 lookup. Implausible mastering values (peak outside
    100–10000 nits, minimum above 1 nit) keep the lookup, with a warning.
  - (2) `--verify` checks the source range and the clamped measured L1 on every frame of a
    generated RPU, and reports per field how many scenes the generator's limits changed.
- **Done 2026-10-17: step 4, `ms_weight` A/B.** Blind on the C9 (Plex on the Shield, Dolby
  Vision Cinema Home, DV badge on all four files): no difference on either Fury Road cut, so
  generated L2 keeps `ms_weight` 2048. Retail RPUs in the development corpus carry 512, 0 and 2048
  (three titles each). Evidence: `~/mkvdovi-work/p10-ms-weight-2026-10-17/`
  ([log](ROADMAP_LOG.md) 2026-10-17).

### WS6: final-RPU corpus and playback procedure

- **Done 2026-10-17: (2) the written playback procedure,** [`docs/PLAYBACK.md`](PLAYBACK.md),
  used for the WS6 and P10 viewings and corrected afterwards with what they showed (owner asked
  Claude to make the corrections).

### WS8: test material

- **Done 2026-10-05 (former item 5):** real material per format. The development tier holds 45
  entries (it lives outside the repository, see CLAUDE.md "Testing quirks"); 29 further cuts are
  held out, unanalyzed, for a `cm_analyze` qualification run. Added on 2026-10-04 and 2026-10-05,
  no Profile 7 FEL:
  - **HDR10+:** Deadloch (Amazon WEB-DL, Profile B), The Shining (disc, DV MEL + HDR10+),
    Alien (disc, Profile A) and Alita: Battle Angel (disc, DV MEL + HDR10+ Profile A on the same
    master, so its retail L1 is an authored reference for exactly the frames the HDR10+
    metadata describes).
  - **HLG:** Wimbledon 2024 and Glastonbury 2025 (iPlayer), The Green Planet (iPlayer, nature),
    a Champions League broadcast capture (50p, starts at an open-GOP CRA).
  - **HDR10 and Profile 7 MEL / 8.1:** Joker: Folie à Deux (MEL, 1000 nits, starts at a CRA),
    Skyfall (MEL, per-shot L1), Exodus: Gods and Kings (1100-nit master), Star Trek (2009, no
    MaxCLL), Inside Out 2 (Disney+ 8.1, animation; its L1 is static and is not used as a
    reference) and The Revenant (bright snow; an injected hybrid, its metadata is not used).
  Measurements and what was rejected as a reference: [`docs/ROADMAP_LOG.md`](ROADMAP_LOG.md).

### E7: completeness

- Fixed 2026-10-11: `--verify` warns, not fails, on L6 MaxCLL/MaxFALL 0 in a passed-through
  Profile 7 MEL RPU (`delivery` is `None`); generated RPUs, missing or malformed fields and MaxDML 0
  still fail.

### E13: module size refactor

- **Done 2026-10-17: step 5, analyzer split** (pure move, 7 commits). `analysis/frame.rs` →
  `frame/{mod,peak}.rs` (peak estimators and grain statistics in `peak.rs`), `analysis/gpu.rs` →
  `gpu/{mod,backend}.rs` (the `cuda`-gated backend; `include_str!("../kernels.cu")`), `pipeline.rs`
  → `pipeline/{mod,analyze,crop_space,scenes}.rs`; test modules in files under their old names.
  Gates: `verify_move.py` PURE MOVE OK per commit, the fmt commit reproduced, 125 analyzer test names
  identical, fmt/clippy (also `cuda`)/tests pass (only allowed skips), the L1 gate without
  `--update`, CUDA parity PASS, and 12 optimizer-enabled runs (synthetic PQ/HLG, d1, g3 bt2100 and
  preset, r1; CPU and CUDA, `gpu: true`) byte-identical `.bin` and sidecar to main@941489d
  ([log](ROADMAP_LOG.md) 2026-10-17).

### Checked and kept (2026-10-03)


The review re-examined these decisions and found no evidence to change them:

- **Max-RGB as the L1 domain** and **the L1 average as the mean of PQ max-RGB**, unfiltered.
- **The 819 average floor** (CM v2.9): retail averages sit at exactly 819 on 24 of 32 and 25 of 35
  shots of two retail cuts.
- **Shot-constant L1**: all nine retail RPUs change L1 only at shot starts.
- **Neutral L2 for analysis output.**
- **Nearest-neighbour chroma** for max-RGB: within about 10 codes of native 4:2:0 ingest
  ([VALIDATION.md §7](VALIDATION.md)). A correctly sited reconstruction has not been compared
  on saturated edges; reopen only with such a measurement.
- **Stream copy for MEL and HLG.** With the FEL compositor gone, no path encodes video.

## Item detail as of 2026-10-03

The full roadmap rows before they were shortened on 2026-10-04, verbatim.

### Priority table

- **1** (P8, P7)
  - Work: HLG → Profile 8.4 (`--hlg-composer bt2100` and the input refusal landed 2026-10-03; bt2100
    made the default by owner decision before the playback test, which the owner runs with it):
    composer that keeps neutrals neutral, fitted to the BT.2100 / BT.2408 1000-nit HLG-to-PQ
    conversion. Refuse full-range or non-BT.2020 HLG instead of warning.
  - Evidence: The fixed preset decodes 75% grey to R′G′B′ 2384/2387/2439 in 12-bit PQ codes (blue 52
    codes high, ΔE_ITP 6.8) and reaches ΔE_ITP 10.3 near black. Its `ycc_to_rgb` and `rgb_to_lms`
    matrices are plain BT.2020, so nothing compensates. Nominal peak white decodes to about 1150
    nits and L1 clamps it to 1000. Every HLG output is affected on a display that applies the
    composer.
  - Gate: Default since 2026-10-03 by owner decision. Whether devices accept a mapping that is not
    the preset is unverified; the WS6 playback test decides whether it stays (`--hlg-composer
    preset` is the fallback).
- **2** (P9)
  - Work: HDR10+ → Profile 8.1: hybrid mode with the scene list and peak from HDR10+ and the
    average, minimum and crop from pixels.
  - Evidence: `dovi_tool` takes L1 from the first frame of each HDR10+ scene: average = PQ of a
    linear-light mean rounded to whole nits, minimum 0, no measured L5. On the HDR10+ test cut it
    reads 156 to 505 codes (median 264) above the analyzer's mean of PQ max-RGB in all 11 scenes.
    The cause is not isolated: PQ concavity and the producer's own measurement are not separated.
  - Gate: Opt-in; scored on the development tier before any default change.
- **3** (P10)
  - Work: Deliver what was measured: pass `source_min_pq` / `source_max_pq` explicitly, record
    measured against delivered values, decide whether to write L1 in-process to avoid the
    generator's clamp.
  - Evidence: `dovi_tool generate` writes an L1 minimum above 12 codes as 12 (135 of 435 test
    scenes), a maximum below 2081 as 2081 (24 of 435) and an average below 819 as 819. It maps a
    mastering peak other than 1000/2000/4000/10000 nits to 1000 and a mastering minimum other than ≤
    0.001 or exactly 0.005 nits to 0. Retail RPUs carry L1 minima above 12 codes (up to 251).
  - Gate: The source-range fix has no open question. Writing unclamped L1 needs WS7 or a playback
    test to show it is at least as good.
- **4** (E8, E9, P1, E10)
  - Work: Code defects with narrow reach: histogram percentile reader; `--pre-denoise` values;
    half-resolution CPU default; L1 scaling note.
  - Evidence: The percentile reader returns bin/255 on a histogram split into 64 + 192 bins, so a
    1000-nit value reads as about 305 nits; it reaches the RPU only with `--peak-source
    histogram99/999` or `--peak-domain luma` with a non-conservative profile. `--pre-denoise`
    advertises `nlmeans`, but any value other than `median3` does nothing. CPU-only hosts default to
    half-resolution `FAST_BILINEAR` analysis, which averages small highlights; the effect is
    unmeasured.
  - Gate: Reader and option fixes: unit tests. CPU default: measure first.
- **5** (P11)
  - Work: `--mdfix` replaces the whole RPU: decide between a targeted repair that keeps unaffected
    levels and full regeneration.
  - Evidence: Authored L2 and L4 are replaced by neutral L2 and no L4. Authored trims are far from
    neutral: up to 928 codes on slope and 1189 on power at the 100-nit target on one MEL title; L4
    is on every frame of all nine retail RPUs. Against a targeted repair: trims were authored
    against the authored L1 and shot list.
  - Gate: Open decision.
- **6** (WS7)
  - Work: Evaluation in displayed-picture units: a histogram-domain display-mapping simulator, then
    ColorVideoVDP on a few cuts.
  - Evidence: Recomputed with open curves for a 1000-nit shot on a 1000-nit panel: L1 max +75 / +140
    codes costs 14.6% / 24.4% at the peak with libplacebo's spline and 2.5% / 4.5% with the ITU-R
    BT.2390 EETF, and nothing when L1 max stays below the panel peak. Reading low clips highlights.
  - Gate: Simulator output reproduces these numbers. It does not model a Dolby display (limits under
    WS7).
- **7** (WS8)
  - Work: Test material: grain on the synthetic highlights and unaligned highlight positions, a
    grainy twin from the same master, transitions.
  - Evidence: The synthetic highlight pair writes its highlights after the grain and aligned to the
    chroma quad; the grainy twin comes from a different master (about ±50 codes); no test cut
    contains a dissolve or a fade.
  - Gate: Needed before 9 can be scored.
- **8** (WS2, E4)
  - Work: Scene detection: second signal for whole-picture motion; strong cuts closer than 12
    frames.
  - Evidence: Missed cuts dominate on two whole-picture-motion cuts: 7 detected against 32 authored
    shots, 10 against 36. Eight authored shots are shorter than 12 frames.
  - Gate: Precision and recall against authored shot lists, no loss on the other cuts.
- **9** (WS1, WS2, WS4)
  - Work: Research, default unchanged: grain-robust peak; per-frame L1 inside detected transitions;
    L4; automatic trims.
  - Evidence: No spatial statistic passes on the clean/grainy twins (WS1). All nine retail RPUs are
    shot-constant in L1 (WS2). Nothing can validate L4 or trims in the open (WS7).
  - Gate: Each stays opt-in or unbuilt until its gate in the tables below is met.
- **10** (FEL)
  - Work: Profile 7 FEL: **placeholder.** The compositor was removed on 2026-10-03 and FEL inputs
    are refused. A design that delivers FEL information without re-encoding is tracked in
    [`docs/FEL_PLAN.md`](FEL_PLAN.md).
  - Evidence: See the progress log.
  - Gate: Set in the plan.
- **Conditional** (R2, WS5)
  - Work: Profile 5 through an established encoder, only if matched playback tests justify it

### P0 (Core complete)

Measured per-scene L1 (minimum, max-RGB mean, maximum) reaches the RPU as explicit `dovi_tool
generate` shots and bypasses optimizer targets. A missing, invalid, or mismatched sidecar re-runs
analysis. The old `--madvr-file --use-custom-targets` generation, where L1 max follows optimizer
`target_pq` and L1 avg is a placeholder, is reachable only through `--legacy-madvr-l1`. Checked
2026-10-01 on the final RPU of one real HDR10 clip (33 scenes), three real HLG clips (96 scenes) and
the synthetic HDR10 clip: every scene's L1 equals the sidecar after the generator's limits (minimum
at most 12, maximum at least 2081, average at least 819). These limits are rules of `dovi_tool` and
the `dolby_vision` crate, not of ETSI GS CCM 001; what they do to the measured values is P10.

### P1 (Partial)

Source-honest generation is the default. Open: decide whether full-resolution every-frame analysis
becomes the CPU default. Today `auto` resolves to `accurate` only with CUDA analysis and to
`balanced` otherwise; measure the CPU cost first. `balanced` downsizes with `FAST_BILINEAR` at half
resolution, which averages small highlights, where CUDA samples full-resolution pixels with a
stride; the size of the effect on L1 max is unmeasured (2026-10-03) and should be measured before
any more elaborate peak estimator. `fast` also copies each measurement into two skipped frames, so
cuts land on a 3-frame grid and peaks on skipped frames are missed.

### P8 (Landed; default bt2100; playback test open)

HLG → Profile 8.4 composer. 2026-10-03: `--hlg-composer bt2100` implemented as designed in
[`docs/HLG_COMPOSER.md`](HLG_COMPOSER.md) (neutral spread 0.005 of a 12-bit code, nominal white 1000
nits, colour-patch ΔE_ITP 11.8 against 26.1 in libplacebo's render; HLG colour input contract
enforced). Default switched to `bt2100` the same day by owner decision; the WS6 playback test still
has to show that devices apply it (`--hlg-composer preset` is the fallback). Background before the
change: `mkvdovi` wrote the preset in every HLG output. 4:2:0 chroma siting measured 2026-10-05
against the spec composer: up to 18 codes of L1 max per scene, so the analyzer decode is to move to
the spec's (progress log, 2026-10-05). Background: the fixed,
phone-derived preset of the `dolby_vision` crate. Its chroma MMR tints neutrals; recomputed from the
preset coefficients through the 8.4 decode (12-bit PQ codes R′/G′/B′, ΔE_ITP against a neutral of
the same luminance): code 200 → 879/868/793, 10.3; code 502 → 1819/1813/1851, 4.5; code 721 (75%) →
2384/2387/2439, 6.8; code 940 → 3134/3143/3155, about 1150 nits luminance. The preset's `ycc_to_rgb`
and `rgb_to_lms` are plain BT.2020, so the tint is not compensated later in the chain. In luma the
preset is close to the reference (75% HLG decodes to 208 nits against 203 in BT.2408). Plan: fit the
same mapping syntax (8-piece luma polynomial, order-3 chroma MMR) to the public BT.2100 / BT.2408
1000-nit HLG-to-PQ conversion with neutrals preserved and nominal white at 1000 nits; weight the low
end, where the tint is largest; fit colour behaviour, not only the grey ramp. The emitted RPU and
the analyzer's decode must change together, with a new `luminance_mapping` value in the sidecar.
Opt-in first. Unverified: whether playback devices apply a composer that is not the preset, and how
visible the tint is on a TV (nothing was measured on a display); both need the WS6 playback test.

### P9 (Open)

HDR10+ → Profile 8.1 L1. `mkvdovi` never analyzes HDR10+ inputs; `dovi_tool generate
--hdr10plus-json` takes L1 from the first frame of each HDR10+ scene, with minimum 0, average = PQ
of the linear-light mean of max-RGB rounded to whole nits, and no measured crop. On the HDR10+ test
cut (11 scenes, no letterbox) this average is 156 to 505 codes (median 264) above the analyzer's
mean of PQ max-RGB. The rounding alone moves a 0.7-nit scene by 71 codes. How much of the gap is PQ
concavity and how much the producer's own measurement is not separated; the sidecar has no
linear-light mean to test it. Plan: opt-in hybrid mode (HDR10+ scene list and peak; average, minimum
and L5 from pixels), scored on the development tier before any default change; a pixel fallback for
missing or implausible HDR10+ statistics. The panel peak is still not passed as a trim target, and
suspicious scene peaks still only warn.

### P10 (Open)

Measured against delivered. `dovi_tool generate` (2.3.4, checked on its output) clamps each L1: a
minimum above 12 codes (0.00026 nits) becomes 12, a maximum below 2081 (100 nits) becomes 2081, an
average below 819 (2.43 nits) becomes 819; `mkvdovi` requests the CM v2.9 average floor, otherwise
it would be 1229. Of 435 test scenes, 135 have a measured minimum above 12 and 24 a maximum below
2081. Retail RPUs carry minima above 12 (up to 251 codes), so the minimum cap is the generator's,
not a rule every deliverable obeys. For Profile 8.1 the generator derives `source_min_pq` /
`source_max_pq` from L6 through a lookup: a mastering peak other than 1000/2000/4000/10000 nits
gives 3079 (1000 nits), a mastering minimum other than ≤ 0.001 or exactly 0.005 nits gives 0;
`mkvdovi` does not pass the two fields. Plan: (1) pass `source_min_pq` / `source_max_pq` explicitly
from the mastering metadata; (2) record measured and delivered L1 per scene and report the
difference in `--verify`; (3) decide whether to write L1 in-process (the `dolby_vision` crate is
already a dependency) so the measured minimum and sub-100-nit maxima reach the RPU. Step 3 needs
evidence from WS7 or playback; raising the average floor to 1229 is not planned. Also open:
generated L2 carries `ms_weight` 2048 where the retail RPUs carry 512 or 0; the effect is
unverified.

### P11 (Open; decision)

`--mdfix` on Profile 7 MEL and Profile 8 regenerates the whole RPU from a clean base layer, so
authored L2 and L4 are replaced by neutral L2 and no L4, authored L5 is reduced to one sampled value
and L6 comes from the container. Authored trims in the retail RPUs are far from neutral: at the
100-nit target slope 1120 to 1384 and power 859 to 1149 against the neutral 2048 on one MEL title,
typically 100 to 400 codes on the others; L4 is present on every frame of all nine. The open
decision: a targeted repair that replaces only the defective level and keeps the others (`dovi_tool`
can carry the display metadata over unchanged), against the finding that trims were authored for the
authored L1 and shot list (the analyzer's average read 24 to 169 codes lower on one cut and its
segmentation differed by up to 4.6× in shot count), so new L1 under old trims applies a correction
to a curve it was not made for. Until decided, `--mdfix` should state in its output which authored
levels it drops.

### WS1 (Partial)

Measurement core, per-scene minimum passed to the generator (which then clamps it, P10), and the
max-RGB-mean average domain have shipped. Open: a grain-robust peak. Raw max-RGB reads +92.6 / +74.4
codes hot against `cm_analyze` v2; the first opt-in robust estimator reached +80.4 / +66.4 and
missed its promotion gate ([VALIDATION.md §7](VALIDATION.md)). It also lowered flat highlights and
was replaced on 2026-10-02 by a rule on the shape of the histogram top ([TECHNICAL_REFERENCE.md
§2.4](TECHNICAL_REFERENCE.md)), which keeps flat highlights far above the picture and removes 39 to
77% of the per-frame bias of three clean/grain pairs (17 to 55% of the mean absolute error), but
lowers small highlights near the grain by up to 5.2 sigma, lowers clean content by 3 to 21 codes per
frame, raises in-shot variation by 10% and leaves a grainy retail cut at +54 against its embedded
L1; it has not been scored against `cm_analyze`. Three histogram-only designs (tail shape, sigma
estimate, shot aggregation) were tried on one development corpus, and none separated grain from
clean detail or an isolated grain pixel from a small specular. Spatial statistics were measured on
2026-10-03 on the clean/grainy twins (median and range of the error against the clean raw maximum,
12 frames): raw +112 (−58 to +216); 3x3 sliding minimum −22 (−338 to +90), losing up to 314 codes on
clean frames; `[1 3 3 1]/8` prefilter +22.5 (−198 to +117), losing up to 157; quad-aligned 2x2
minimum +23 (−155 to +148), losing up to 99. Compared in the same statistic, they remove 55 to 70%
of the grain excess. The 3x3 minimum and the prefilter read a 2x2 highlight more than 1000 codes
low; the 2x2 minimum keeps it only because the test highlights are aligned to the chroma quad (WS8).
On grain correlated over two pixels a 3x3 minimum still leaves about 3 sigma in simulation. None
passes, and the 3x3 window and the prefilter should not be built as estimators on these numbers.
Public prior art for spatial smoothing before L1 is WO2021247670A1; it does not validate any of
these. The 5.2-sigma reach of the current rule is set for white noise; the simulated max-RGB excess
at 8 megapixels is 5.8 sigma. Research track: next is better test material (WS8) and the
display-unit scale (WS7), which shows that an over-read costs nothing while L1 max stays below the
panel peak; do not enable the robust estimator by default. The new estimator must run on CPU and
CUDA with identical output (integer counts, fixed-point sums, order-independent reductions; see
[`docs/CUDA_PIPELINE.md`](CUDA_PIPELINE.md)), as the current `robust` estimator does since
2026-10-02 (`median3` is still CPU-only). Its frozen synthetic gate must include what temporal
persistence can wrongly remove: a small specular, a one-frame flash, a highlight on the first or
last frame of a shot, a 2–3 frame specular and a fade. HLG max-RGB shipped in v0.5.0. Also open:
true target-gamut peaks.

### WS2 (Partial)

Initial shot aggregation shipped: the shot maximum is the maximum of its frame peaks, so one
retained grain spike can set a whole shot. A pooled two-level shot rule and a 4-pixel support floor
were prototyped on 2026-10-02 and not adopted: the floor erases 1 to 3 pixel highlights and moves
clean shot peaks by 7 to 58 codes, and the pooled rule lowers highlights within about two sigma of
the shot maximum. Scene averages are unbiased since sidecar version 4 (2026-10-01): they are the
mean of unfiltered frame means; before, a forward-only EMA made a 24-frame fade read 893 codes
instead of 1569 ([VALIDATION.md §9](VALIDATION.md)). The `cm_analyze` v2 average comparison has not
been repeated for version 4. Scene boundaries (2026-10-02): the detector chooses cuts after analysis
from a flash-tolerant score against the local frame-to-frame level; 142 of 168 authored cuts matched
with 13 extra on ten real-content cuts. Checked 2026-10-03 against the nine retail RPUs: L1 changes
only at shot starts (0 changes elsewhere), so shot-constant L1 is kept. L4 is present on every
frame; its anchor correlates with the analyzer's per-frame average at r = 0.94 to 0.99 in eight RPUs
and 0.71 in one, equally well with the luma average, so it does not decide the average domain. In 9
of 18 test cuts the analyzer's scenes leave fewer frames more than 100 codes from their segment mean
than the authored shots do; missed cuts dominate only on two whole-picture-motion cuts (7 scenes
against 32 authored shots, 10 against 36). Open, in this order: (1) a second scene signal for those
pictures (E4) and strong cuts closer than `--min-scene-length` 12 (eight authored shots in three
cuts are shorter), by a confidence exception, not a lower global minimum; (2) research, opt-in:
per-frame L1 inside detected dissolves and fades through the generator's per-frame edits, which
needs a per-frame peak in the sidecar (a version bump) and transition test material (WS8), and can
itself cause pumping; (3) L4 emission, deferred until something can validate it (no open renderer
reads L4); (4) robust aggregation (investigated with WS1).

### WS6 (Open)

Final-RPU regression corpus covering grain, saturated highlights, raised blacks, fades, flashes,
rapid cuts, and changing aspect ratios. Checks run on the RPU extracted from the muxed file. Add a
Shield/TV playback procedure comparing matched material from the same master, recording player,
firmware, TV picture mode, and HDMI path. The procedure is the gate for P8 (does the device apply a
fitted 8.4 composer) and for the default changes of P9 and P10.

### WS7 (Open)

Evaluation in displayed-picture units. (1) A histogram-domain display-mapping simulator in a tool
crate outside the workspace: per-frame PQ histograms and an L1 stream go through libplacebo's
spline, the SMPTE ST 2094-10 curve and the ITU-R BT.2390 EETF for 100-, 600- and 1000-nit panels,
and candidate metadata is compared with reference metadata as change in displayed luminance, clipped
highlight share and frame-to-frame steps. It needs a per-frame histogram dump from the analyzer
(integer counts, identical on CPU and CUDA). (2) ColorVideoVDP on rendered output of a few cuts.
Recomputed 2026-10-03 for a 1000-nit shot on a 1000-nit panel (change at 10 / 100 / 200 nits /
peak): spline, L1 max +75 codes −3.5 / −5.9 / −7.8 / −14.6%, +140 codes −6.5 / −10.4 / −13.6 /
−24.4%; BT.2390 EETF −2.5% / −4.5% at the peak and nothing below 200 nits; a shot whose L1 max stays
below the panel peak is unchanged; L1 max 100 codes low on a 600-nit panel brightens mid-tones by 5
to 11% and clips everything above it. The average sets mid-tone placement in both open curves, so an
average error is of the same order as a peak error. Limits to state with every result: open curves
are not a Dolby display; libplacebo reads only L1 max and avg and the source range (and treats L1
max as luminance), so trims, L1 min, L4 and L11 cannot be evaluated in the open; libplacebo's tone
mapping changed on 2026-09-30, so the version must be pinned; the development host's libplacebo runs
on software Vulkan (about 6 fps at 4K) and ffmpeg's filter has no target-peak option, so a 600-nit
render needs another front end; released ColorVideoVDP (0.5.7) runs, but the cross-display metric
adaptation needs an unreleased version and its repository declares no licence.

### WS8 (Open)

Item 5, real material per format, was done on 2026-10-05 (progress log). Test material the
2026-10-03 review found wanting. (1) The synthetic highlight pair writes its
highlights after the grain, so they carry none and the clean and grainy twins are identical on them;
all 2x2 highlights sit on even coordinates and fill exactly one chroma quad. Add grain on the
highlight and odd offsets. (2) The grainy twin of the clean/grainy pair comes from a different
master and conversion (median level up to 71 codes higher, raw maximum below the clean one on one
frame), so "clean is truth" holds only to about ±50 codes. Build a twin from the same master. (3) No
test cut contains a dissolve or a fade. Add synthetic cross-dissolves and fades built from real
shots (blended in PQ code and in linear light) with their intervals as truth, and retail cuts with
authored transitions. (4) Keep a held-out split: synthetic references and open implementations for
development, licensed reference output for scoring only ([`docs/PROVENANCE.md`](PROVENANCE.md)).

### FEL (Placeholder)

Profile 7 FEL. The BL+EL compositor and its re-encode were removed on 2026-10-03 because the
composed picture did not match the reconstruction in ETSI GS CCM 001 (progress log). `mkvdovi`
refuses Profile 7 FEL inputs, keeps the source, and continues with the next file. The only FEL work
of interest is what can be delivered without re-encoding: the base layer stays bit-exact and FEL
information is carried, as far as that is possible, in the Profile 8.1 RPU. Design, open questions
and what was learned are in [`docs/FEL_PLAN.md`](FEL_PLAN.md). This row replaces F1 (compositing),
F2 (FEL-discard mode) and R1 (metadata fit). Profile 7 MEL conversion is unchanged: the enhancement
layer is dropped and the video is copied (see P11 for `--mdfix`).

### R2 (Conditional)

Profile 5. Genuine Profile 5 uses the IPT signal representation, so HDR10 BL → Profile 5 requires
decoding, color transformation, and re-encoding. Feasible through an established encoder (Resolve
Studio, Dolby Encoding Engine); an open-source Profile 5 encoder in this project is substantial
separate work; changing profile flags on untouched HEVC is not a target. Precondition: a matched
HDR10 / P8.1 / correctly encoded P5 playback comparison from the same master with the playback chain
recorded.

### E8 (Open)

Histogram percentile reader. The 256-bin luma histogram is split into 64 bins below PQ(100 nits) and
192 above, but `compute_histogram_percentile_pq` and `find_highlight_knee_nits`
(`hdr_analyzer_mvp/src/analysis/histogram.rs`) convert a bin index back with bin/255: the lower edge
of bin 64 (100 nits) reads as 5.2 nits and a 1000-nit value as about 305 nits. It reaches the
`.bin`, the sidecar and the RPU only with `--peak-source histogram99/histogram999`, or with
`--peak-domain luma` and a non-conservative optimizer profile, where `histogram99` is the default.
`mkvdovi` never selects either, and `--peak-estimator percentile` uses the uniform 4096-bin
histogram, so default output is unaffected. Fix: one shared bin-edge function for writer and
readers, with a round-trip test.
