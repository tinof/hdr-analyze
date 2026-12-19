# HDR-Analyze Roadmap

This is the single source of truth for active `hdr-analyze` work. Completed changes belong in
[`CHANGELOG.md`](CHANGELOG.md); current user-facing behavior belongs in
[`docs/FORMAT_COMPATIBILITY.md`](docs/FORMAT_COMPATIBILITY.md); technical accuracy analysis belongs in
[`docs/CM_ANALYZE_PARITY.md`](docs/CM_ANALYZE_PARITY.md). The full text of each progress step and the
measurement detail behind the items are in [`docs/ROADMAP_LOG.md`](docs/ROADMAP_LOG.md).

> **North star:** a fully open-source, research-based analyzer whose measurement accuracy stands up
> against the reference tooling it is compared to. Parity is measured, never asserted.

Status meanings: **Open** has not shipped; **Partial** has useful pieces in place but does not meet
the stated outcome; **Core complete** meets the original gate but retains named follow-up work;
**Deferred** is intentionally not scheduled. Items with no follow-up left move to the changelog.

**Step format.** Every open step is one line that `/ship:roadmap-next` reads:
`- [<ID>][tags] <step>. Gate: <evidence>.` with an optional `Needs: <ID>[, <ID>]` for a prerequisite
(`Needs: <ID> (code)` also accepts a step that has landed with its gate pending). IDs are
`<item>.<n>` (for example `P1.2`), assigned once and never reused or renumbered; the numbers are
the ones the items used before the step format (E14 step 5 → `E14.5`). A new step takes 1 + the
highest number ever used for that item in `ROADMAP.md`, `docs/ROADMAP_LOG.md` and `Roadmap-Step:`
commit trailers. A step without a gate, or with `Gate: TODO(owner)`, waits for the owner. Done
steps from before the step format are cited in the log as "<item> step <n>", not by step ID, so a
`Needs:` names only open steps.

| Tag | Meaning |
|---|---|
| `desk` | Code or doc work; needs nothing |
| `owner` | Needs the owner: a decision, material or a test only they can run |
| `reassess` | A stop point: its outcome decides what follows, so `/ship:land` writes a **Reassess** line in Next up when it closes the step and the next `/ship:roadmap-next` re-plans |
| `gpu` | Needs probe `gpu` (an NVIDIA GPU here, or Modal): the step touches a `cuda-parity` path or its gate runs `scripts/gpu-parity.sh` |
| `corpus` | Needs probe `corpus`: the gate is scored on real content (`~/mkvdovi-work/corpus/dev`; the RPU baselines run on its cuts) |
| `batch` | Fit for an unattended `/ship:roadmap-batch` run (owner, 2026-11-15) |

**How to update.** Format: `~/.claude/skills/ship/reference/roadmap-format.md`; project rules:
[`.claude/workflow.md`](.claude/workflow.md).
- This file holds open work and the context its steps cite. Closed steps, Done notes and
  measurements are in
  [`docs/ROADMAP_LOG.md`](docs/ROADMAP_LOG.md) (the progress-log table and the Done notes moved there
  on 2026-10-26).
- When a step ships, `/ship:land` removes its line, updates the item's status, and adds the step's full
  text with the gate evidence to [`docs/ROADMAP_LOG.md`](docs/ROADMAP_LOG.md) under
  `## <date>: <ID> <title> (PR #<n>)`.
- A step whose gate needs evidence that does not exist yet stays, with `Landed: PR #<n>; gate
  pending.` appended.
- Measurements go to the log or to the doc the item links, not into the item. An item with no
  steps left moves to the log.

**Next up** is a checkpoint. When a step ships, `/ship:land` removes it from Next up and promotes the
rest, or writes a **Reassess** line when what it learned changes the plan; `/ship:roadmap-next`
confirms the block instead of re-ranking unless something changed (its ready queue,
`~/.claude/skills/ship/scripts/roadmap-ready.sh`, decides). A **Checked** bullet (date, commit,
`file:line`) on each examined item lets a later run re-check only what changed since that commit.
Only IDs inside an owner-list entry's bold lead count as waiting for the owner.

### Next up (checked 2026-12-15 at main@bcc365a)
<!-- roadmap-next: rev=7 scope=all config=4ee7f8cb3938 probes=gpu:fail,corpus:fail,setsid:ok ready=97d81e6764c6 -->

**Reassess:** Steering 2026-12-19. Test 8.4 playback first and handle look failures while awaiting the C9 verdict.

### Waiting for the owner

Steps that need a decision, material or a test only the owner can provide. Other steps of the
same item stay startable. `/ship:roadmap-next` reads this list; remove an entry when it is settled.

- **WS4.11:** view the HLG 8.4 pulse file on the C9 (built 2026-12-19).
- **WS6.9: metered, on the "Metered tests (later)" list below** (owner, 2026-10-29).
- **FEL:** offline work reopened (owner, 2026-11-12); no step or gate on `main` yet.
- **E1.2:** whether CI gets the Modal token. **E19.8:** upload the corpus to Google Drive.

### Metered tests (later)

Tests that need the owner's X-Rite i1Display Pro on the Windows PC. The owner runs them when the
roadmap reaches them; by-eye tests come first (owner, 2026-10-29). Each one also has an entry
under "Waiting for the owner", which is the list `/ship:roadmap-next` reads.

- **WS6.9: meter the neutral-finder probe** (the WS6.8 files, 15 runs, about 40 minutes;
  ArgyllCMS 3.5.0 on the PC). It measures the per-gain neutral with an instrument (WS6.9).

### Release plan (2026-11-04)

Which steps ship in which release. Rules for the bump and the timing: [`docs/RELEASING.md`](docs/RELEASING.md).
`/ship:roadmap-next` keeps this table current. Latest release: v0.9.0 (2026-11-26; P15, E15.1, E15.2, E12.2
and the batched fixes); v0.8.0 (2026-11-04) shipped P1.1, P9.2, P9.3 and E12.1.

**Next release point:** a batched patch when fixes have collected (rule 2), or a minor when a step
tagged `Release: minor` merges.

| Release | Content | Trigger / gate |
|---|---|---|
| none | WS4.11, E13.6–E13.21, E14.3–E14.6 (tests and the pre-PR gate only; order in E14) | No user-visible change |
| next patch | WS4.10 | Batch with other fixes |
| next minor (v0.10.0) | Merged since v0.9.0: E8.1 (L1 sidecar v8) and E9.1 (they move the default `.bin`), E7.4, P6.3, E12.3, E20.1, WS1.7 (opt-in `--peak-estimator`), WS4.2 (sidecar v9), WS4.3 (`--look`) | MINOR by rule 1 (changed sidecar contract); cut now, no rc (owner, 2026-12-03) |
| a later minor | WS4.12, WS4.20, WS4.13, WS4.14 (HLG sidecar and opt-in looks) | Keep separate from the pending v0.10.0 cut |
| a later minor | WS1.6 (default estimator change; the opt-in WS1.5 shipped in v0.9.0) | MINOR |
| 1.0.0 | P8 playback verified on the LG OLED C9 (met 2026-10-13) and the WS6 `code / 1023` question answered (met 2026-10-29, WS6.6); a second device is not required (owner, 2026-10-17); sidecar schema and CLI unchanged for one minor cycle (the semantics-only sidecars v7 and v8 do not restart it: owner, 2026-11-18 and 2026-11-27); no open priority-1 defect | Owner decision |

## Priorities

Order (2026-10-03, confirmed by the owner 2026-10-16): defects that make delivered output wrong for
every file of an input type; then the evaluation infrastructure every later decision needs; then
improvements with measured evidence; then research. Items 1 to 5 are about what is delivered, 6
and 7 about how it is judged. The evidence for each priority is in its items and in
[`docs/ROADMAP_LOG.md`](docs/ROADMAP_LOG.md#priority-table).

**Focus (set 2026-12-19):** E19.6, E19.1–E19.4, E19.7 (move GPU work to Modal), then WS4.11, WS4.10: which 8.4 trims reach the C9, and failed look requests. Keep the v0.10.0 release decision.

1. **HLG → Profile 8.4 composer and grading** (P8, WS6.9, WS4.11, WS4.12, WS4.20, WS4.13, WS4.21, WS4.14, WS4.22, WS4.23). `--hlg-composer bt2100` is the default (owner);
   `preset` is the fallback.
   Outcome: an HLG file converted to Dolby Vision shows its original's colours and brightness on
   a Dolby Vision TV, with optional grading tested on the Shield Pro and C9.
   Gate: WS4.22 and WS4.23 for grading. Add-on rollout requires H1.37. Composer confirmed on C9 (WS6.6). WS6.9 stays on the metered list.
2. **HDR10+ → Profile 8.1 hybrid mode** (P9): scene list = union of HDR10+ starts and the analyzer's
   cuts (chosen 2026-10-13), peak per piece from HDR10+; average, minimum and crop from pixels; hybrid
   is the default since the holdout scoring passed (PR #84).
   Outcome: an HDR10+ file converts with the scene peaks its own metadata states; incomplete
   metadata is never used silently.
   Gate: met; the priority ended on 2026-11-17 (owner).
3. **Deliver what was measured** (P10): source range and the measured-against-delivered report
   landed 2026-10-04; the max floor stays (P10.3, 2026-12-03); open: the measured minimum (P10.5).
   Outcome: the brightness values in the delivered file are the measured ones; where the
   generator changes one, the tool reports it.
   Gate: a blinded C9 A/B decides P10.5.
4. **Narrow code defects** (E8, P6, E7): histogram percentile reader, `--pre-denoise`
   values.
   Outcome: options and readouts do what they say, and a source that contradicts its own
   metadata gets a warning.
   Gate: unit tests for the reader and the option (E8.1, E9.1).
5. **L6 fidelity** (P12): `--mdfix` full regeneration stays (owner, 2026-10-13). Open: a
   container-stated mastering minimum loses 0.0001 nits in L6 (P12.2).
   Outcome: the mastering-display values in the converted file are exactly the ones the source
   states.
   Gate: the P12.2 gate.
6. **Evaluation in displayed-picture units** (WS7): histogram-domain display-mapping simulator, then
   ColorVideoVDP on a few cuts (WS7.1, WS7.2).
   Outcome: an accuracy change is judged by how much it changes the displayed picture, not only
   by metadata codes.
   Gate: the simulator reproduces the recomputed numbers in WS7.
7. **Test material** (WS8): grain on synthetic highlights, unaligned positions, a same-master grainy
   twin, transitions. Needed before 9 can be scored.
   Outcome: every measurement question has test clips with a known right answer, so a change is
   proven before it ships.
   Gate: per item in WS8.
8. **Scene detection** (WS2.1, E4): second signal for whole-picture motion; strong cuts closer than
   12 frames.
   Outcome: metadata changes exactly where the film cuts, also in fast action and between
   look-alike shots.
   Gate: precision and recall against authored shot lists, no loss on the other cuts.
9. **Research, default unchanged** (WS1, WS2.2, WS2.4): ST 2094-10 reduced-set and grain-robust
   peak; per-frame L1 inside detected transitions; L4. Each stays opt-in or unbuilt
   until its gate is met.
   Outcome: new peak and transition methods can be tried as options; none becomes the default
   before it beats the current one on real films.
   Gate: per item (WS1 and WS2.2–WS2.4). The remaining HDR10 look work stays under WS4.
10. **Per-shot dynamic contrast, opt-in** (P14): `mkvdovi --dynamic-contrast`, off by default
    (P14.1), then the playback acceptance (P14.2). Its own priority since 2026-12-03 (owner).
    Outcome: a title that looks dull can be converted with more contrast per shot, on request;
    every other conversion is unchanged.
    Gate: the P14.2 gate.
11. **Profile 7 FEL** (FEL). See [`docs/FEL_PLAN.md`](docs/FEL_PLAN.md); offline work reopened by
    the owner (2026-11-12), `mkvdovi` code after v0.9.0.
    Outcome: a Profile 7 FEL disc plays as Profile 8.1 with as much of the FEL's picture gain as
    metadata can carry, never re-encoded.
    Gate: none until a step states one.
12. **Engineering backlog** (E13, E14, E12, E1, E2, E3, E6, E11, E18, E19, E20, P3, WS0, WS6): the
    remaining E13 PRs (E13.6–E13.22), the E14 test audit, remote GPU
    measurement (E19, owner, 2026-11-25), CI and corpus
    gates (E1, WS0, WS6.1), crop and L5 per scene (E2, P3), debug options,
    provenance and open-GOP scoring (E3, E6, E11), hot-file
    byte budgets (E18), delivery throughput (E20, owner, 2026-12-03). Ranked below 1–11; added
    2026-10-18 so `/ship:roadmap-next` can reach them (owner).
    Outcome: the tools stay safe to change and release: CPU and GPU give the same result, and
    tests catch a regression before a file does.
    Gate: per item.
13. **Library and player integration; a new output format** (P16, R3). Added 2026-11-14; kept
    last (owner, 2026-12-03): the Focus pulls single steps forward when the fork asks.
    Outcome: a player such as the NuvioTV fork links hdr-analyze as a library and writes Dolby
    Vision metadata without the command-line tools.
    Gate: per step.

- **Owner direction (2026-11-14):** hdr-analyze becomes the library for players, the NuvioTV fork
  first: the analysis core as a lib crate and a C ABI built with cargo-c, as `libdovi` is; no
  playback engine here (P16). The directions of 2026-11-04 to 2026-11-09 are carried out
  ([log](docs/ROADMAP_LOG.md) 2026-11-14).
- **Sequencing (E13, 2026-10-07):** each move is a pure-move PR with the acceptance gate in its
  item; no other branch is open in the files it moves (the contract's Branching rule; owner,
  2026-12-03, so the moves E13.18, E13.19 and E13.22 carry `[batch]`). The function splits
  E13.6–E13.13 and E13.20, E13.21 are behaviour-neutral PRs, not moves.
- **Conditional** (R2, WS5): Profile 5 through an established encoder, only if matched playback
  tests justify it.
- **Kept by decision:** a successful conversion deletes a non-DV source (source retention); with
  E7.2 and E7.3, only after their checks pass (E7 gate (3), owner, 2026-11-07).
  The WS6 corpus and playback procedure grow alongside items 1 to 3, which
  each need a playback check.
- **Deferred:** display-target optimizers (P4) and broader hardware acceleration (E5).

## Conversion quality

### P3: L5 from the crop

- **Status:** Core complete. L5 comes from the full-resolution crop; sampled source L5 keeps
  precedence for Dolby Vision inputs; history in [the log](docs/ROADMAP_LOG.md) (2026-10-29).
  Open: P3.1.
- **Gate:** the E2 (1) gate; per-scene L5 offsets come from the per-scene crop (owner,
  2026-10-17).
- [P3.1][gpu][corpus] Changing aspect ratios need per-scene L5 offsets; done together with E2.1,
  on the same branch. Gate: the item gate (the E2.1 gate; per-scene L5 offsets come from the
  per-scene crop).

### P4: display-targeted workflow

- **Status:** Deferred. Opt-in `--target-nits` display-targeted workflow wired into optimizer
  behavior.
- **Gate:** reopen only when the WS7 simulator shows that display-targeted L1 lowers the
  displayed-luminance error on a target panel (owner, 2026-10-17).

### P5: L9 primaries

- **Status:** Done, no step open. L9 detection prefers mastering-display primaries and has an
  override; the HDR10+ extract retries with `--skip-reorder` (P5.1, [log](docs/ROADMAP_LOG.md)).
  Kept because `docs/CM_ANALYZE_PARITY.md` cites P5.
- **Gate:** step 1: a test in which the normal `hdr10plus_tool extract` fails and the
  `--skip-reorder` fallback produces a JSON whose frame count equals the video's, and one in which
  the fallback is not used (both sides; owner, 2026-10-17).

### P6: source consistency warnings

- **Status:** Partial. The P6.2 checks warn and P6.3 checks a Profile 8 record against its RPU
  ([log](docs/ROADMAP_LOG.md), 2026-11-17 and 2026-11-27); open: P6.4 (HDR Vivid).
- **Gate:** step 1: a written list of concrete checks (for example MaxCLL above the mastering
  peak, HDR10+ and ST 2086 disagreeing) in `docs/ROADMAP_LOG.md`, from which the owner picks.
  Step 2: each picked check warns on a clip that has the problem and stays silent on one that does
  not, and all RPU baselines stay byte-identical (owner, 2026-10-17).
- [P6.4][corpus] Warn when an input carries HDR Vivid (CUVA T.35 SEI), whose dynamic metadata the
  conversion drops. Gate: the item's step 2 gate.

### P8: HLG → Profile 8.4 composer

- **Status:** Core complete. Default bt2100, playback confirmed on an LG OLED C9 (2026-10-13);
  history in [the log](docs/ROADMAP_LOG.md) (2026-10-29). The WS6 `code / 1023` question is
  answered for the C9 (below).

### P9: HDR10+ → Profile 8.1 L1

- **Status:** Done, no step open: hybrid is the HDR10+ default (PR #84); partial or uncountable
  coverage refuses an explicit hybrid (P9.4–P9.6; [log](docs/ROADMAP_LOG.md)). Kept because
  Priorities 2 names only P9 and `mkvdovi/src/pipeline/hybrid.rs` cites ROADMAP P9.
- **Gate:** hybrid met (PR #84); its plan and the step 1 rule moved to the log (2026-11-05). The
  panel peak is not a trim target; suspicious scene peaks only warn. Peak is not scored against
  retail: hybrid takes the `dovi_tool` HDR10+ peak, about 104 codes below retail on the holdout.

### P10: measured against delivered

- **Status:** Partial. Steps 1, 2 and 4 and P10.3 (max floor kept) are done
  ([log](docs/ROADMAP_LOG.md), PR #171); open: P10.5 (L1 minimum, blinded C9 A/B).
- `dovi_tool generate` clamps L1 (minimum ≤ 12, maximum ≥ 2081, average ≥ 819). Numbers:
  [`docs/CM_ANALYZE_PARITY.md`](docs/CM_ANALYZE_PARITY.md).
- **Gate:** the P10.5 gate (priority 3). Step 4's gate, done 2026-10-17: a blinded
  A/B on the LG OLED C9 of `ms_weight` 2048 against 512; no visible difference closes the step
  with 2048 unchanged.
- [P10.5][corpus] Decide whether the measured L1 minimum reaches the RPU (`dovi_tool generate`
  writes at most 12; the C9 reacts to L1 min, WS6.11). The agent builds the A/B files; the viewing
  is the owner's, on "Waiting for the owner" once delivered. Gate: a blinded A/B on the C9 of four
  development cuts whose dark scenes measure well above 12 codes; a pair shares one base layer and
  differs only in L1 min (capped against measured); each cut twice, sides swapped, in a scrambled
  order (8 pairs, "which looks better", no difference allowed). Measured wins with at least 6 of 8
  picks and both showings of at least 3 cuts; else the cap stays. A win makes it the default, in
  its own step (owner, 2026-11-26).

### P12: L6 mastering display fidelity

- **Status:** Partial. P12.1 closed: `--mdfix` takes the mastering display from the source L6
  ([log](docs/ROADMAP_LOG.md), PR #134). Open: P12.2, the container-side minimum truncation.
- **Defect (found 2026-11-17, P12.1):** a container-stated mastering minimum loses 0.0001 nits for 573
  of the 10,001 four-decimal values: `Level6::from_nits` truncates `min_dml * 10000`
  (`dovi_rpu_builder/src/params.rs:139`, called from `mkvdovi/src/metadata/rpu_config.rs:162`), so
  0.0003 nits becomes raw 2. P12.1 converts the source RPU's minimum without the loss
  (`pipeline/config.rs` `min_dml_nits`); the container path does not. 0.0001 and 0.005 are exact.
- [P12.2][corpus][batch] Write a container-stated mastering minimum to L6 without the truncation loss.
  Gate: a unit test over every four-decimal minimum from 0 to 1 nit; every RPU baseline
  byte-identical (`sha256sum`).
- **Checked 2026-12-15 @bcc365a:** the container minimum goes from `read_static_metadata` to
  `rpu_params` (`mkvdovi/src/metadata/rpu_config.rs:162`) and `Level6::from_nits`, which truncates
  (`dovi_rpu_builder/src/params.rs:139`); `min_dml_nits` (`pipeline/config.rs:202`) is the
  conversion P12.1 uses for the source L6.

### P14: per-shot dynamic contrast (opt-in)

- **Status:** Open. A prototype on the local branch `exp/dynamic-contrast` (Oracle host,
  `tools/dyncon_proto/`, 353da3c..31802c9) writes one tone curve per shot into the 8.1 reshaping
  over a bit-exact base layer; the owner preferred it on the C9 at strength 0.85 on a very dim
  series ([log](docs/ROADMAP_LOG.md), 2026-11-04, 2026-11-14). Open: P14.1 and P14.2.
- **Scope (owner, 2026-11-04):** opt-in for the few titles that look dull; off by default. No
  in-player variant: curves from the RPU's own L1/L3 missed the histogram curves by 15 to 42
  codes, because web RPUs often sit on the L1 floors without L3.
- **Gate:** the C9 shows that the display applies 8.1 reshaping (chroma-offset canary turned the
  picture green, 2026-11-04: met). Then P14.1 and P14.2.
- [P14.1][corpus] `mkvdovi --dynamic-contrast <off|low|medium|high>` (strength 0.35 / 0.6 / 0.85,
  default off) and its curve planner, a Rust port of the prototype without I/O: from per-shot
  luma histograms to each shot's reshaping and curve-mapped L1/L3. The planner ports the anchors
  with the neighbour blend, the APL taper (full effect at a shot luma APL of 6 nits, none at 30),
  the tangential rejoin at 1000 nits or above (the fade widens until its slope stays ≥ 0.25), the
  C1 fit with penalty refits, the chroma MMR scale (the curve's PQ slope, clamped to 0.8..1.8),
  and the guards with strength back-off to the identity; it reports how many shots backed off and
  how many got the identity. Inputs: HDR10 and HDR10+ (generated 8.1 RPU), and a new P8.1 path
  that keeps the source RPU when every frame's reshaping is the 8.1 identity and rewrites only its
  reshaping and L1/L3. Refused before temp work: P8.1 with other reshaping, P5, P7 (MEL fast path
  and `--mdfix`), FEL and 8.4. The flag always runs the analyzer for histograms; the plan names
  the transport (a sidecar version bump on all three sides, or a `.bin` reader validated against
  the input). L1/L3 keep the RPU's floors: 819 avg for a generated RPU (`metadata/rpu_config.rs`), 2081/1229
  plus L3 for a kept CM v4.0 source, no L3 for CM v2.9. `--verify` checks the delivered L1/L3
  against the sidecar statistics mapped through each shot's written curve and the reshaping
  against the plan (identity with the flag off); it never drops the L1 check. The flag goes into
  `pipeline::resume_settings`. Gate: unit tests red on the parent show, on synthetic and recorded
  shot histograms, that every written curve stays within 1.5 codes of the identity from below
  over codes 64..940, has slope ≤ 2.5 and never reverses; that shots at or above 30 nits APL get
  the identity; that each chroma scale is the clamped PQ slope; and that on the four test cuts the
  curves from the histograms the flag uses match the prototype's `plan.json` within 2 codes.
  Tests red on the parent cover each refusal, a kept P8.1 RPU whose other levels survive byte for
  byte, and a `--verify` that fails without the curve-mapped expectation; `--verify` passes with
  the flag on and off; with the flag off every RPU baseline is byte-identical (`sha256sum`).
- [P14.2][owner] Playback acceptance. Gate: on the C9, a full converted episode of the dim
  series at `high` looks better than its source, and a well-exposed title looks unchanged
  (owner verdict). Needs: P14.1.

### P15: playback manifest for the NuvioTV fork

- **Status:** Core complete: P15.1 to P15.5 are done ([log](docs/ROADMAP_LOG.md)), no step is
  open; it stays because the code, [`docs/PLAYBACK_MANIFEST.md`](docs/PLAYBACK_MANIFEST.md) and
  the Release plan cite P15.

### P16: library and player integration

- **Status:** Open. `dovi_rpu_builder` (E16) with its manifest reader (P15) is the library today;
  the analyzer's measurement is not. Versioning is decided (P16.3, [log](docs/ROADMAP_LOG.md)
  2026-11-14). Open: P16.1, P16.2, P16.4 to P16.8.
- **Scope (owner, 2026-11-14):** a Rust API and a C ABI that players link; player code stays in
  the NuvioTV fork. Plan and the fork step each step serves:
  [`docs/RPU_BUILDER.md`](docs/RPU_BUILDER.md) "Library plan".
- [P16.1][gpu][corpus] An analysis-core lib crate: per-frame statistics on plain planes, the HLG
  decode and shot L1, without FFmpeg, CUDA or file I/O; `hdr_analyzer_mvp` calls it. Gate: `.bin`,
  sidecars, the L1 gate, `scripts/gpu-parity.sh` and the RPU baselines byte-identical; CI checks
  the crate for `aarch64-linux-android`. Needs: P16.7.
- [P16.2][desk] A C ABI for `dovi_rpu_builder` and its manifest reader (`capi` feature, cargo-c;
  unstable, with a versioned header).
  Gate: a C example in CI writes an 8.1 and an 8.4 RPU byte-identical to the Rust API's, and a
  test on the shipped build shows that no call unwinds into C.
- [P16.4][corpus] The cost of decimation: per-shot L1 at sample rates 2 and 3, downscale 2 and 4,
  without top-layer `_N` pictures and IRAP only, against full analysis. Gate: the error table in
  `docs/VALIDATION.md`.
- [P16.5][corpus] A causal scene detector in the core, with a stated delay and an irreversible
  commit rule. Gate: its cut and per-shot L1 disagreement with the global detector on the
  development tier, in `docs/VALIDATION.md`. Needs: P16.1.
- [P16.6][desk] Playback manifest version 2 (`docs/PLAYBACK_MANIFEST.md`,
  `dovi_rpu_builder/src/manifest/`): one design for per-shot reshaping with curve-mapped L1/L3
  (P14), deciding how its L3 relates to version 1's `look` L3 (WS4.8; one L3 per RPU), and
  complete per-AU RPUs of varying length (FEL). Gate: reader tests red on the parent for
  both payloads; a version 1 manifest still reads. Needs: P14.1 (code).
- [P16.7][desk] Split the versions as `docs/RELEASING.md` "Library crates" states
  (`Cargo.toml`s, `scripts/ci/release-version-check.sh`, `CLAUDE.md`). Gate: the version check
  passes with both lines and fails on a mismatch in either (test).
- [P16.8][owner] Publish the library crates on crates.io (conditions in `docs/RELEASING.md`).
  Gate: the three conditions of `docs/RELEASING.md` "Library crates" hold (the C ABI exists; the
  NuvioTV fork took one library bump without an API break; the `hdr10plus` pin no longer blocks a
  consumer), `cargo publish --dry-run` passes for each library crate, and the owner publishes
  (owner, 2026-11-17). Needs: P16.2, P16.7.

## `cm_analyze` parity

The detailed gap table and validation method live in
[`docs/CM_ANALYZE_PARITY.md`](docs/CM_ANALYZE_PARITY.md). These workstreams are dependency ordered.

### WS0: L1 scoring tools

- **Status:** Complete, no step open: the gate is met with the WS0.1 cases in the CI L1 gate
  ([log](docs/ROADMAP_LOG.md), 2026-12-04); the item stays because E1's gate (1) and
  `scripts/ci/l1-regression-gate.sh` cite it.
- **Gate:** the CI L1 gate covers the WS8 synthetic cases (grain on highlights, a flash, a fade, an
  aspect-ratio change), each with committed references (owner, 2026-10-17).

### WS1: grain-robust peak

- **Status:** Partial. Measurement core, scene minimum, max-RGB-mean average, HLG max-RGB, the
  opt-in PQ ST 2094-10 reduced-set peak (WS1.5) and mkvdovi's opt-in `--peak-estimator` (WS1.7)
  have shipped ([log](docs/ROADMAP_LOG.md)). Open: WS1.6, WS1.1 and a grain-robust peak.
- A grain-robust peak is missing. Raw max-RGB reads hot against `cm_analyze` v2
  ([VALIDATION.md §7](docs/VALIDATION.md)). The current opt-in `robust` rule
  ([TECHNICAL_REFERENCE.md §2.4](docs/TECHNICAL_REFERENCE.md)) removes part of the grain bias but
  lowers small highlights near the grain and clean content, and has not been scored against
  `cm_analyze`. No histogram-only or spatial statistic tried so far passes.
- **Finding (2026-10-05):** the default `max` peak also reads high on clean retail sources
  (+88 to +162 codes per shot on two Profile 7 MEL titles), so grain does not explain it. Find
  what does before more grain-estimator work.
- **Half explained (2026-11-07):** SMPTE ST 2094-10 §6.1.2 takes L1 over 2×2 block averages, the
  analyzer over single pixels. On 82 retail shots that cuts the floored per-shot MAE from 138.9
  to 78.1 codes ([parity](docs/CM_ANALYZE_PARITY.md)). Lead for the rest: retail L1 is measured
  before the encode.
- **Target (owner, 2026-11-07):** L1 max is the ST 2094-10 statistic, 2×2 blocks averaged in linear
  light; synthetic truth is the standard's value (for an off-grid 2×2 specular ~300 codes below
  its pixel peak).
- **Rules for a new estimator:** identical output on CPU and CUDA (see
  [`docs/CUDA_PIPELINE.md`](docs/CUDA_PIPELINE.md)); its frozen synthetic gate includes a small
  specular, a one-frame flash, a highlight on the first or last frame of a shot, a 2–3 frame
  specular and a fade.
- **Gate:** (owner, 2026-10-17; target 2026-11-07) a new estimator becomes the default only if, on
  the development tier, its pooled per-shot peak MAE against retail L1 is lower than the default's;
  no case of the frozen synthetic gate is more than 1 code further from the standard's value than
  the default; CPU = CUDA; and the result is confirmed on unseen holdout cuts. Step (1) closes
  with a written explanation of the clean-source over-read that a test reproduces. Do not enable
  the robust estimator by default before this.
- [WS1.1][corpus] Explain the clean-source over-read; the reduced set explains about half
  (2026-11-07). Gate: a written explanation of the clean-source over-read that a test reproduces.
- [WS1.2][corpus] The display-unit scale (WS7). Gate: the peak errors of `max` and `robust`
  reported in WS7 simulator units (displayed-luminance change, 1000-nit panel) beside the code
  errors on the development tier (owner, 2026-10-17). Needs: WS7.1.
- [WS1.3][gpu][corpus] A grain-robust peak. Gate: the item gate (beats the default on pooled
  per-shot peak MAE against retail on the development tier, no frozen synthetic case more than
  1 code further from the standard's value, CPU = CUDA, confirmed on unseen holdout cuts).
  Needs: WS1.1.
- [WS1.6][gpu][corpus][reassess] Make the WS1.5 estimator the default; mkvdovi's hybrid path then
  accepts it (`mkvdovi/src/pipeline/hybrid.rs:163` takes only `max`). Gate: the item gate, the
  definition frozen before the run on the unseen Skyfall and Joker holdout cuts (retail L1); shots
  below retail, the largest under-read and the WS7 display-unit cost beside the MAE.
  Needs: WS1.5, WS7.1, WS8.1.

### WS2: shots and scene averages

- **Status:** Partial. Shot-constant L1 and unbiased scene averages (sidecar v4) are in place;
  the `cm_analyze` v2 average comparison is not repeated for v4; history in
  [the log](docs/ROADMAP_LOG.md) (2026-10-29). Open: WS2.1, WS2.2, WS2.4; step 3 (L4) deferred.
- **Gate:** step 1: precision and recall against authored shot lists, no loss on the other cuts
  (priority 8). Step 2: on WS8 transition material, per-frame L1 inside detected dissolves and
  fades is closer to the truth than shot-constant L1, and the WS7 simulator shows no added
  frame-to-frame steps (no pumping); opt-in only. Step 3: reopen when an open renderer or a tested
  device reads L4. Step 4: the WS1 gate (owner, 2026-10-17).
- Steps in this order:
- [WS2.1][gpu][corpus] A second scene signal for whole-picture motion (E4.1, E4.2), and strong cuts
  closer than `--min-scene-length` 12, by a confidence exception, not a lower global minimum.
  Gate: precision and recall against authored shot lists, no loss on the other cuts (priority 8).
- [WS2.2][gpu][corpus] Research, opt-in: per-frame L1 inside detected dissolves and fades; needs a
  per-frame peak in the sidecar (a version bump; P9.2 adds a per-frame max in sidecar v6) and
  transition test material (WS8.3), and can cause pumping. Gate: on WS8 transition material, per-frame L1 inside detected dissolves and fades
  is closer to the truth than shot-constant L1, and the WS7 simulator shows no added
  frame-to-frame steps (no pumping); opt-in only. Needs: WS8.3, WS7.1, P9.2 (code).
- Step 3, deferred (no step line, like the deferred items): L4 emission, until something can
  validate it (no open renderer reads L4). Reopen when an open renderer or a tested device reads
  L4 (owner, 2026-10-17); it then becomes WS2.3. ETSI TS 103 572 §4.3 defines L4 publicly: a
  temporally filtered mean and spread of PQ max-RGB, reset at scene cuts.
- [WS2.4][gpu][corpus] Robust aggregation (investigated with WS1.3). Gate: the WS1 gate. Needs:
  WS1.1.

### WS4: generated L3 and trims (the look)

- **Status:** Open; Focus. WS4.1–WS4.4 and WS4.7–WS4.9 are in ([log](docs/ROADMAP_LOG.md));
  open: CPU cost, review, a failed look step, HLG, the colourist.
- **Gate:** HDR10 default validated on one title and one display (owner). WS4.16 widens it. HLG requires WS4.22 and WS4.23.
- **Checked 2026-12-15 @bcc365a:** `mkvdovi/src/pipeline/config.rs:82` applies the look to shots.
- [WS4.5][owner][reassess] Weekly review of the conversion records and advised looks; refit
  `auto` when they agree. Gate: the owner's verdict, in the log.
- [WS4.6][gpu] Cut the CPU cost of the light level (WS4.2: analysis 23% slower). Gate: CPU
  fps within 5% of 0f170cc; parity; WS4.3's APL check holds. Parked (owner, 2026-12-11): code and
  unit tests on branch `fix/ws4-6-light-cpu-cost`, gates not run.
- [WS4.10][desk] A failed look step stops and says why: `--look FILE` refuses an unusable file,
  the advisor retries, and one command runs analysis, advisor and conversion and asks on a
  failure. Gate: tests red on the parent.
- [WS4.11][owner][reassess] View one 8.4 file on the C9 (Plex, Shield Pro): L1 average, L3, L8
  power and L8 saturation pulses and a steady control. Gate: the owner reports pulse or steady per
  section. Advance only controls that respond; stop if neither L3 nor L8 does. Nuvio manifests and
  the per-target L8 split come after a response. See [HLG trials](docs/ROADMAP_LOG.md#hlg-trials).
- [WS4.12][gpu] Sidecar active-area linear luminance for both HLG composers. Gate: CPU/CUDA
  patches agree, stale caches miss, PQ unchanged, `scripts/gpu-parity.sh` passes. Needs: WS4.11.
- [WS4.20][desk] Opt-in 8.4 L3 residuals against written L1. Gate: ordered effective levels on
  synthetic fixtures from Sweetpea edge cases, unchanged off and frame parity with `--verify`. Needs: WS4.12.
- [WS4.13][corpus][reassess] Opt-in auto with bounded L8 power and saturation. Gate: target tests
  and owner blind C9 verdict on off/L3/auto for two HLG titles. Default off. Needs: WS4.20.
- [WS4.21][desk] Extend #199 blind preview to 8.4. Gate: composer patches match WS4.12,
  mismatched inputs fail and `tool:display_sim` passes. Needs: WS4.20.
- [WS4.14][desk] HLG sheets and bounded advisor proposals. Gate: parent-red tests for valid
  looks, stale inputs, invalid proposals and reproducible RPUs. Needs: WS4.13.
- [WS4.22][desk][reassess] Compare Claude with the deterministic winner on both titles.
  Gate: report weighted trims separately from simulation and record owner blind verdicts. Needs: WS4.14, WS4.21.
- [WS4.23][desk] Audit L2/5/6/9/11/254. Gate: decoded fixtures verify signaling, bars, light
  provenance and compatibility limits. Needs: WS4.20.
- [WS4.15][desk] The advisor as the title's colourist: its own brief, wide limits, a shadow view
  of the dark sheets, the median of three answers. Gate: on three unlike titles, the trims of
  each title's own shots differ more between titles than two runs of one title.
  Landed: PR #192; gate pending.
- [WS4.16][desk][reassess] Blinded A/B on a title unlike the first: `off`, `auto`, the advised
  look. Gate: the owner's verdict. Needs: WS4.15.
- [WS4.17][desk] The owner's verdicts reach the advisor's prompt. Gate: tests red on the parent.
- [WS4.18][desk] Look file version 2: a look per sequence of shots, in `mkvdovi` and the advisor.
  Gate: tests red on the parent; a version 1 file gives the same RPU. Needs: WS4.16.
- [WS4.19][owner][reassess] C9 playback check on a `rtx-vsr-modal` TrueHDR 4K HDR10 episode
  (`--peak-estimator percentile` with `--look auto` vs `off` and `l3`): confirm whether `auto`
  holds on SDR-to-HDR upconversions or needs a TrueHDR note in `docs/LOOK.md`. Gate: owner's
  verdict in the log.

### WS5: CM metadata XML export

- **Status:** Deferred. Nothing built; history in [the log](docs/ROADMAP_LOG.md) (2026-10-29).
  Worthwhile only if the external Profile 5 authoring route (R2) is chosen.
- **Gate:** only if R2 is reopened; R2's gate covers it (owner, 2026-10-17).

### WS6: final-RPU corpus and playback procedure

- **Status:** Open. `code / 1023` holds on the C9. It applies L1, L3, L8 and, in CM v2.9 RPUs,
  L2; L2 in a CM v4.0 RPU, L6 and L11 changed nothing ([log](docs/ROADMAP_LOG.md), 2026-11-25,
  2026-12-07). Open: WS6.1, WS6.9
  (metered; method in [`docs/PLAYBACK.md`](docs/PLAYBACK.md) "Metered tests").
- Final-RPU regression corpus covering grain, saturated highlights, raised blacks, fades, flashes,
  rapid cuts and changing aspect ratios; checks run on the RPU extracted from the muxed file.
- A Shield/TV playback procedure comparing matched material from the same master, recording player,
  firmware, TV picture mode and HDMI path. It is the gate for P8, the WS6 normalization question
  and P10's device steps.
- **Gate:** (owner, 2026-10-17) (1) `scripts/rpu-baseline.sh` holds one captured baseline per
  listed feature; (2) the procedure is written (a docs section plus a `VIEWING_GUIDE.txt`
  template recording player, firmware, picture mode and HDMI path) and used once, for (3); (3) a
  discriminating canary, a composer that is neutral under one normalization and visibly coloured
  under the other, checked in libplacebo first, viewed on the LG OLED C9, answer recorded; or
  (owner, 2026-10-22) the neutral-finder probe (WS6.9), when its fit of neutral code against
  gain separates the two normalizations, answer recorded.
- [WS6.1][corpus] The final-RPU regression corpus. Gate: `scripts/rpu-baseline.sh` holds one
  captured baseline per listed feature.
- [WS6.9][owner][reassess] View or measure the neutral-finder probe on the LG OLED C9. Read by eye
  on 2026-10-29 (status above): gate not met; what remains is the metered run on the "Metered
  tests (later)" list (owner, 2026-10-29), with `probe_meter.py check` first and the WS6.8 build in
  `~/mkvdovi-work/ws6-neutral-probe-2026-10-27/build/`, re-delivered as a Plex show. Gate: the apparent
  neutral BL chroma code per gain recorded in the log (to about ±0.5 code by eye, ±0.25 metered),
  with the fit of neutral code against gain. Its intercept at gain 0 is the input-side reading
  (arm A: 911.6 under `code / 1023`, 912.4 under `code / 1024`, 912.2 under a 12-bit `4·code / 4095`
  tunnel), the slope the gain-dependent shift; the outcome follows the probe's pre-registered
  rules (`PREREG.md` draft 2). Needs: WS6.8. Landed: PR #80; gate pending.

### WS7: evaluation in displayed-picture units

- **Status:** Partial. The display-mapping simulator and the analyzer's histogram dump shipped
  (WS7.1, [log](docs/ROADMAP_LOG.md) 2026-11-19). Open: WS7.2.
- **Plan:** (1) a histogram-domain display-mapping simulator in a tool crate outside the workspace:
  per-frame PQ histograms and an L1 stream through libplacebo's spline, the SMPTE ST 2094-10 curve
  and the ITU-R BT.2390 EETF for 100-, 600- and 1000-nit panels, comparing candidate with reference
  metadata as change in displayed luminance, clipped highlight share and frame-to-frame steps. It
  needs a per-frame histogram dump from the analyzer (integer counts, identical on CPU and CUDA).
  (2) ColorVideoVDP on rendered output of a few cuts.
- **Gate:** the simulator reproduces the numbers recomputed on 2026-10-03
  ([`docs/CM_ANALYZE_PARITY.md`](docs/CM_ANALYZE_PARITY.md)): for a 1000-nit shot on a 1000-nit
  panel, L1 max +75 / +140 codes costs 14.6% / 24.4% at the peak with the spline, and nothing while
  L1 max stays below the panel peak.
- [WS7.2][corpus] ColorVideoVDP on a few cuts. Gate: ColorVideoVDP JOD scores for candidate against
  reference metadata on three development cuts, renderer and versions pinned, recorded in the log
  next to the simulator's numbers for the same cuts (owner, 2026-10-17). Needs: WS7.1.
- **Limits to state with every result:** open curves are not a Dolby display; libplacebo reads only
  L1 max/avg and the source range, so trims, L1 min, L4 and L11 cannot be evaluated in the open;
  libplacebo is pinned at 7.387.0 (`scripts/build-libplacebo.sh`); a render matches the curve only
  with peak detection off ([`docs/CM_ANALYZE_PARITY.md`](docs/CM_ANALYZE_PARITY.md)); host limits in
  [`docs/ROADMAP_LOG.md`](docs/ROADMAP_LOG.md#ws7-open).
- **Checked 2026-11-25 @c8a9b4f:** from WS7.1 (PR #140): a 7.387.0 render maps a frame whose L1 max
  exceeds the display peak into a dynamic target with an exposure change (1027 nits, exposure
  0.973 on the gate scenario), so WS7.2 states the exposure of every render.

### WS8: test material

- **Status:** Partial. Real material per format (2026-10-05) and the grainy, off-grid highlight
  pair (WS8.1) are in [the log](docs/ROADMAP_LOG.md) (2026-11-09). Open: WS8.2 to WS8.4;
  WS8.4 fixes the split before WS8.2 and WS8.3 pick real shots.
- **Gate:** per item: synthetic material comes from a committed, reproducible generator; truth
  files are present; the L1 gate or the development corpus uses the material (owner, 2026-10-17).
- [WS8.2][corpus] A grainy twin from the same master as the clean one (today "clean is truth"
  holds only to about ±50 codes). Gate: the item gate. Needs: WS8.4.
- [WS8.3][corpus] Synthetic cross-dissolves and fades built from real shots (blended in PQ code and
  in linear light) with their intervals as truth, and retail cuts with authored transitions. Gate:
  the item gate. Needs: WS8.4.
- [WS8.4][desk] A held-out split: synthetic references and open implementations for development,
  licensed reference output for scoring only ([`docs/PROVENANCE.md`](docs/PROVENANCE.md)): it
  scores holdouts that have no retail Dolby Vision, and a frozen estimator report-only, never a
  choice between variants (owner, 2026-11-07). Gate: the item gate.

## Dolby Vision profile work

### FEL: Profile 7 FEL

- **Status:** Deferred for `mkvdovi`; the owner reopened offline work on 2026-11-12. The compositor
  was removed and Profile 7 FEL inputs are refused; history in [the log](docs/ROADMAP_LOG.md)
  (2026-10-29, 2026-11-14). No step on `main` yet; a fixed-pixel 8.1 chroma canary needs new code
  (`canary-rpu` takes only bt2100 8.4).
- The only FEL work of interest keeps the base layer bit-exact and carries FEL information, as far
  as possible, in the Profile 8.1 RPU: [`docs/FEL_PLAN.md`](docs/FEL_PLAN.md). This item replaces
  F1, F2 and R1. Profile 7 MEL conversion is unchanged.
- **Timing (owner, 2026-11-12):** the offline work runs on a local branch beside v0.9.0 and
  re-encodes no test file. FEL code enters `mkvdovi` only after v0.9.0 and after E7.1, E13.12,
  E13.13, E13.14 and E13.16, whose functions it hooks into.
- **Gate:** none on `main` until the first `mkvdovi` step states one.
- Prior art: AetherEngine 7.61.0 (2026-11-08) ships candidates b and c during playback (FEL_PLAN
  section 9; [log](docs/ROADMAP_LOG.md) 2026-11-05, 2026-11-14). Delivery to the fork: P16.6.

### R2: Profile 5

- **Status:** Deferred; conditional. Genuine Profile 5 uses IPT, so HDR10 BL → Profile 5 needs
  decoding, colour transformation and re-encoding: feasible through an established encoder
  (Resolve Studio, Dolby Encoding Engine), not in this project. Changing profile flags on untouched
  HEVC is not a target.
- **Gate:** a matched HDR10 / P8.1 / correctly encoded P5 playback comparison from the same master
  with the playback chain recorded (the precondition for any work).

### R3: SMPTE ST 2094-50

- **Status:** Open; a desk study only. An open dynamic-metadata standard (Application #5,
  finalised 2026-08; [log](docs/ROADMAP_LOG.md) 2026-11-14); nothing here reads or writes it.
- [R3.1][desk] Write `docs/ST2094_50.md`: what the metadata carries, which fields per-shot
  statistics could fill, its carriage in HEVC and Matroska, and which players apply it. Gate:
  each point answered with clause references, and what a generator would still need.

## Engineering backlog

### E1: regression gates

- **Status:** Core complete. CI runs the L1 regression gate, the `--features cuda` clippy and
  synthetic accuracy; history in [the log](docs/ROADMAP_LOG.md) (2026-10-29). Open: E1.2–E1.4.
- **Gate:** (owner, 2026-10-17; (2) on Modal since 2026-12-19) (1) the WS0 gate (step 1 merged
  into WS0.1). (2) A CI job runs `scripts/gpu-parity.sh` on Modal for pushes to `main`/`fix-*` and
  PRs from this repository's branches, never for fork PRs (outside code with the token), and blocks
  on failure. (3) A CI job compiles `kernels.cu` with NVRTC from the pip wheel, without a GPU, and is
  red on a deliberately broken kernel.
- **Checked 2026-12-04 @688c99a:** CI's lint job already compiles `kernels.cu` without a GPU
  (`scripts/gen-kernels-ptx.sh --check`); E1.3 has only the broken-kernel proof left.
- [E1.2][owner] Decide whether CI gets the owner's Modal token as a secret. Gate: the answer, here.
- [E1.4][desk] The CI job of gate (2). Gate: gate (2). Needs: E1.2 (yes).
- [E1.3][desk] Spike: an NVRTC compile-only check of `kernels.cu` without a GPU. Gate: the item's
  gate (3).

### E2: crop detection

- **Status:** Partial. Seven-position crop probing, modal voting and variable-AR union shipped
  (PR #4); history in [the log](docs/ROADMAP_LOG.md) (2026-10-29). Open: E2.1 (with P3.1) and E2.2.
- **Gate:** (owner, 2026-10-17) (1) together with P3: on clips whose aspect ratio changes (WS8),
  each scene's crop and L5 match the visible picture area within 2 px; constant-ratio RPU
  baselines byte-identical; CPU = CUDA. (2) The probe's share of wall time on CUDA is measured on a
  full episode; above 10%, an NVDEC probe that reproduces `detect_crop` exactly (parity test).
- [E2.1][gpu][corpus] Per-scene crop application, a continuity-sensitive follow-up; together with
  P3.1. It needs a second pass, because the crop is fixed before the histograms are built
  (affordable on NVDEC, not on the CPU). Gate: the item's gate (1).
- [E2.2][gpu][corpus] The crop probe decodes on the CPU in CUDA runs: measure its cost on a full
  episode, then decide an NVDEC probe. A kernel crop reduction must reproduce `detect_crop` exactly
  (every 10th sample, at least 10% non-black per row and column, `crop.rs`). Gate: the item's
  gate (2).

### E3: `mkvdovi` debug options

- **Status:** Open. Nothing has shipped; history in [the log](docs/ROADMAP_LOG.md) (2026-10-29).
  Open: E3.1.
- **Gate:** integration tests: `--dry-run` writes nothing and lists the planned steps;
  `--keep-temp` and `--keep-logs` leave their files after a successful run; without the flags the
  behaviour is unchanged (owner, 2026-10-17).
- [E3.1][desk] Add `mkvdovi --dry-run`, `--keep-temp` and `--keep-logs`. Gate: the item gate.

### E4: second scene signal

- **Status:** Open. `--scene-metric hybrid` is still a histogram-only placeholder; history in
  [the log](docs/ROADMAP_LOG.md) (2026-10-29). Open: E4.1 to E4.4; both residuals are
  sensitive to flashes, exposure changes and low texture. Full optical-flow fusion stays deferred.
- **Gate:** precision and recall on held-out authored shot lists, no loss on the other cuts
  (priority 8).
- [E4.1][gpu][corpus] Compare a spatial-thumbnail residual. Gate: the item gate, scored for this
  signal.
- [E4.2][gpu][corpus] Then a motion-compensated residual. Gate: the item gate, scored for this signal.
  Needs: E4.1.
- Prior art for E4.3 and E4.4 (2026-10-26): the CB1 engine of CroqueMr/libreelec-x86-DV
  (`CB1/src/cb1_hdr10_temporal.c:49, 81` at commit 5e63e16) uses both in its live cut detector. It
  is GPL-3.0: the method only, no code copied. Either changes cuts and so L1: the L1 regression
  gate needs `--update` with the reference diff in the PR.
- [E4.3][gpu][corpus] Exposure veto: fit one least-squares gain per channel between the
  downscaled frames on either side of a candidate cut; a gain inside (0.25, 4) with a small
  residual marks a fade or exposure change, not a cut. Targets the flash and exposure sensitivity
  named in the status. Gate: the item gate, scored for this veto.
- [E4.4][gpu][corpus] Shape statistic: the mean-removed frame difference on the downscaled frames
  as a second cut channel next to the chi² histogram score; it catches cuts whose histograms look
  alike (one cut: 7 analyzer scenes against 32 authored shots, `docs/FEL_PLAN.md` section 8). Can
  share E4.1's thumbnail. Gate: the item gate, scored for this signal.

- [E4.5][corpus] After the initial HLG comparison, test offline lookahead that stops look
  smoothing at candidate cuts. Reuse E4.3/E4.4 experiments (CB1 6d32d75, method only).
  Compare with the seven-shot baseline on flashes, fades, dialogue and scene changes.
  Gate: report held-out cut precision and recall and within-scene trim jumps. Keep only a
  reduction in jumps without loss on real cuts. Needs: E4.3, E4.4, WS4.22.

### E5: hardware decode contexts

- **Status:** Deferred. Nothing built; history in [the log](docs/ROADMAP_LOG.md) (2026-10-29).
  It would add VAAPI and VideoToolbox decode device contexts and hardware-frame transfer.
- **Gate:** reopen on a user request; then `.bin` and sidecar byte-identical to software decode on
  the PQ and HLG clips (owner, 2026-10-17).

### E6: provenance

- **Status:** Core complete. Sidecar v2 records analyzer version, input name and size, dimensions,
  transfer, downscale, sample rate, GPU use and crop. Resume temp directories carry a fingerprint
  of input name, size and mtime, mkvdovi version and artifact-affecting settings.
- **Gate:** a global MKV tag on the output (for example `MKVDOVI_TOOLS`) records the versions; a
  test reads it back, and the video stream stays bit-identical (owner, 2026-10-17: in the file,
  not a sidecar).
- [E6.1][desk] Record external tool versions (`dovi_tool`, `mkvmerge`, `ffmpeg`) for each output.
  Gate: the item gate.

### E7: completeness

- **Status:** Done, no step open: every conversion checks the output's RPU count, video timing
  and direct-MKV frame count, and muxes once at the source's rate (E7.1–E7.4;
  [log](docs/ROADMAP_LOG.md)). Kept because `mkvdovi/src/pipeline/mod.rs` and Priorities 4 cite
  the E7 gate.
- **Gate:** (owner, 2026-10-17) (1) a test in which a truncated direct-MKV output is caught by
  frame count and falls back to ffmpeg extraction; (2) the RPU frame count is compared with the
  muxed video on every run (full `--verify` stays opt-in), tested on both sides, with the added time
  per file measured and reported. (3) (owner, 2026-11-07) a failed check of (2) or of E7.3 fails
  the run and keeps the source, tested.

### E8: histogram percentile reader

- **Status:** Done, no step open: readers and writers share the v5 bin layout and the sidecar is
  v8 (E8.1, [log](docs/ROADMAP_LOG.md) 2026-11-27). Kept because E13 and E14 name E8 as their
  validation case.
- **Gate:** a bin-edge round-trip unit test and an optimizer unit test (CUDA parity and the L1 gate
  run with `--disable-optimizer`, so they do not cover it).

### E11: `l1_diff` and open-GOP cuts

- **Status:** Core complete. `tools/l1_diff` re-bases open-GOP cuts on the sidecar v5 skip
  count (2026-10-06); history in [the log](docs/ROADMAP_LOG.md) (2026-10-29). Open: E11.1, the v5
  re-analysis of Joker and the Champions League cut.
- **Gate:** Joker and the Champions League cut re-analyzed with a v5 analyzer, and their per-frame
  `l1_diff` scores in the log (owner, 2026-10-17).
- [E11.1][corpus] Supporting, not the original gate: Joker and the Champions League cut (G4) have
  only v4 runs; scoring Joker's retail L1 per frame needs a re-analysis with a v5 analyzer. Gate:
  the item gate.

### E12: CUDA release binaries

- **Status:** Done. E12.1 (PR #86), E12.2 (PR #136) and E12.3 (PR #165) are in
  [the log](docs/ROADMAP_LOG.md); no step is open. Kept because `release.yml` and
  `scripts/gen-kernels-ptx.sh` cite ROADMAP E12 for the CUDA release build.

### E13: module size refactor

- **Status:** Partial. Steps 2-5, E13.11 and E13.14-E13.17 done; history in
  [the log](docs/ROADMAP_LOG.md). Open: E13.6-E13.10, E13.12, E13.13 and E13.18-E13.22; each
  function over 150 lines carries an `#[expect]` marker naming its step.
- **Gate:** per move (E13.18, E13.19): fmt, clippy (also `--features cuda`), tests;
  the L1 regression gate without `--update`; `scripts/gpu-parity.sh` for analysis paths; for
  mkvdovi, `scripts/rpu-baseline.sh compare --require-identical-l1` against the baselines captured
  at main@e6d63ed in `~/mkvdovi-work/rpu-baseline/refactor-e6d63ed/` (HDR10, HDR10+ captured with
  `-- --hdr10plus-l1 hdr10plus`, HLG, two MEL incl. an open-GOP start; `--mdfix` on MEL and Profile 8; HLG with `--hlg-composer preset`, the
  path without the RPU rewrite; `mdfix/r5` against `p12-1-f4ce701/` since P12.1), and
  `MKVDOVI_CORPUS_DIR=~/mkvdovi-work/corpus/dev cargo test -p mkvdovi corpus_cuts_are_classified_like_their_manifests`,
  the only test that reaches the Profile 7 MEL/FEL branch of `check_hdr_format`, which the step 3
  moves cut through. Each command's result goes in the move's PR body: the pre-PR panel computes
  only fmt, clippy and test (plus the CUDA gates) for mkvdovi paths. An automatic rpu-baseline gate
  would need a baseline-path convention and an update mode for PRs that change the RPU on purpose;
  it is not planned. The mkvdovi gate (E13.12-E13.17, E13.22, E17.1): fmt, clippy, tests, and
  `scripts/rpu-baseline.sh compare --require-identical-l1` against the `default/`, `mdfix/`,
  `preset/` and `hdr10plus/` sets (candidates with `-- --look off`) of `~/mkvdovi-work/rpu-baseline/p12-1-f4ce701/` (since
  P12.1; they equal `0.8.0/` except `mdfix/r5`, which P12.1 changed on purpose).
- [E13.6][gpu][corpus] Split `run_native_analysis_pipeline` (455 lines, `pipeline/analyze.rs`) by
  phase. Gate: fmt, clippy (also `--features cuda`), tests; the L1 regression gate without
  `--update`; `scripts/gpu-parity.sh` PASS; optimizer-enabled CPU and CUDA `.bin` and sidecar
  byte-identical to main on the step 5 run set; for mkvdovi code,
  `scripts/rpu-baseline.sh compare --require-identical-l1` (owner, 2026-10-17: the step 5
  evidence).
- [E13.7][gpu] Chore PR (comments and strings only): stale `gpu.rs` references, now
  `analysis/gpu/mod.rs`, in `kernels.cu:23`, `:52` and the `:54` static_assert message,
  `.claude/workflows/pre-pr-panel.js:133` and `pre-pr-gemini.prompt.md:25`. Gate: a CUDA parity run
  (for the `kernels.cu` edit) and `gemini-harness` (for the prompt edit) pass.
- [E13.8][gpu][corpus] Split `analyze_native_frame_cropped` (276 lines, `analysis/frame/mod.rs`) by
  phase, after E8.1, which edits its bin edges. Gate: as E13.6. Needs: E8.1.
- [E13.9][gpu][corpus] Split `run` (281 lines, `pipeline/mod.rs`) by phase. Gate: as E13.6.
- [E13.10][gpu][corpus] Split `launch_and_collect` (243 lines, `analysis/gpu/backend.rs`) by phase.
  Gate: as E13.6.
- Code lines below are clippy's count (blank and comment lines skipped), 2026-10-28 @dc4882d.
- [E13.12][corpus] Split `convert_file` (`mkvdovi/src/pipeline/mod.rs`) by phase; step 4 left it at
  281 lines. Gate: the mkvdovi gate.
- [E13.13][corpus] Split `verify_post_mux_with_options` (`mkvdovi/src/verify.rs`, 256 lines) by
  phase. Gate: the mkvdovi gate.
- [E13.18][desk][batch] Split `tools/fit_hlg_composer/src/siting.rs` (803 lines, limit 800) as a
  pure move. Gate: `tool:fit_hlg_composer`, and a diff that shows only moved blocks.
- [E13.19][desk][batch] Split `tools/l1_diff/src/main.rs` (948 lines, limit 800) as a pure move with the
  CLI unchanged. Gate: `tool:l1_diff` and the L1
  regression gate without `--update`, and a diff that shows only moved blocks.
- [E13.20][desk] Function lint in the excluded `tools/` crates: `[lints.clippy] too_many_lines =
  "warn"` in each `Cargo.toml` (the root `clippy.toml` threshold applies), with step-named markers;
  `l1_diff` (its `main` is 312 lines) after E13.19. Gate: the `tool:*` gates. Needs: E13.19.
- [E13.21][gpu] Turn on clippy's `style`, `complexity` and `perf` groups (warn) and fix what they
  report: about 30 warnings at @dc4882d (doc list indentation, empty format literals, a regex
  compiled in a loop, one function with 11 arguments). Gate: fmt, clippy (also `--features cuda`),
  tests; the L1 gate without `--update`; `scripts/gpu-parity.sh` when analysis code changes.
- [E13.22][corpus][batch] Split `mkvdovi/src/pipeline/measure.rs` (828 lines, limit 800) as a pure
  move. Gate: the mkvdovi gate, plus a diff that shows only moved blocks.
- **Simplification candidates for later PRs (not in a move):** `read_static_metadata` stores
  `md_*` mastering primaries that nothing reads, and its parser does not match MediaInfo 24.01's
  spellings anyway; two `impl L1Sidecar` blocks.

### E14: test-suite audit

- **Status:** Partial. Steps 1-2 done; steps 3-4 and step 5's high-risk groups done for
  `verify.rs` and the riskiest modules (main@c74effb, #55); history in [the
  log](docs/ROADMAP_LOG.md) (2026-10-29). Open: E14.3-E14.6; smell list for E14.4/E14.5:
  `~/mkvdovi-work/test-audit-2026-10-15/smells-*.md`. Owner, 2026-10-17: in-session tests plus the
  E14.6 mutation gate, no separate test author.
- **Gate:** a clean `check-test-skips` log on the audit host; per-module mutant counts (caught /
  missed / unviable / timeout) before and after; every survivor in a bucket.
- **Order (2026-10-16):** none of it gates a release.
  1. Steps 3 and 4 (mutation runs, triage) are local, in a detached worktree, and need no branch,
     so they can run at any time. Steps 5 and 6 are PRs: they open only when no E13 move PR is in
     flight (the E13 sequencing rule).
  2. Step 3 on the mkvdovi contract modules: `resume.rs`, `external.rs`,
     `metadata/{mod,probe}.rs` and `pipeline/{mod,config,analyzer,hybrid,hdr10plus,temp_dir,mdfix_notice}.rs`
     (413 mutants, about 70 min at `-j 3`), then `metadata/static_metadata.rs` (323, about
     55 min). Triage, then step 5 for the 17 open medium-risk groups (115 mutants) of the c74effb
     run and the medium-risk groups of both new runs.
  3. Step 3 on the analyzer contract files `l1_sidecar.rs`, `leading_pictures.rs`, `ffmpeg_io.rs`
     and `writer.rs` (273; `cargo mutants --list` gives no mutants in `cli.rs`). E13 step 5 does
     not move them.
  4. Step 6, the `--in-diff` gate. Run it by hand
     on two PRs first to measure its cost per PR.
  5. Low-risk groups get no sweep of their own: they are fixed when the step 6 gate lists them in
     code a PR changes. `main.rs`, `progress.rs` and `cli.rs` (142 mutants, mostly output text)
     run last, if at all.
  6. Analyzer numerics after E13 step 5, with E8 as the validation case.
- [E14.3][desk] Mutation baseline (`cargo-mutants`) on `mkvdovi/src`, `verifier/src`,
  `dovi84_composer/src` and the analyzer contract files (`l1_sidecar.rs`, `leading_pictures.rs`,
  `ffmpeg_io.rs`, `writer.rs`, `cli.rs`), after a clean `check-test-skips` baseline on the host.
  Done for `verify.rs` and the riskiest modules; open: the runs in Order 2 and 3 above. Analyzer
  numerics (Order 6) now that E13 step 5 is done, with E8.1 as the validation case. Local, in a
  detached worktree, no branch. Gate: the item gate (clean `check-test-skips` log; per-module
  mutant counts; every survivor in a bucket) for the modules run.
- [E14.4][desk] Triage every survivor (missing test / equivalent / actual bug / dead code /
  characterization); actual-bug survivors go to the owner before any test. Gate: every survivor of
  the E14.3 runs in a bucket. Needs: E14.3.
- Step 5, test-only PRs per crate area (each new test names the mutant it kills or the decision
  side it adds): high-risk groups done (#55). One step per PR from here: E14.5 takes the medium
  groups of the c74effb run; the medium-risk groups of the E14.3 runs get their own step IDs after
  E14.4 (low-risk groups per Order 5). They open only when no E13 move PR is in flight.
- [E14.5][gpu] Tests for the 17 medium-risk groups (115 mutants) of the c74effb run (they include
  `dovi84_composer`, a `cuda-parity` path). Gate: the targeted mutants caught (per-module counts
  before and after), each new test naming its mutant or decision side.
- [E14.6][desk] A `cargo mutants --in-diff` gate in the pre-PR panel for mkvdovi, verifier and
  dovi84_composer logic (fails only on infrastructure errors; survivors listed with their bucket),
  and red-on-parent evidence for fix PRs. Run it by hand on two PRs first to measure its cost per
  PR (Order 4). Gate: the gate runs in the pre-PR panel, fails only on infrastructure errors,
  lists survivors with their bucket, and its cost on two PRs is recorded.

### E15: abort-safe RPU parsing

- **Status:** Done, no step open: E15.1 and E15.2 guard source RPUs through the DM payload
  (`mkvdovi/src/rpu_guard.rs`, [log](docs/ROADMAP_LOG.md)); kept because
  `docs/MKVDOVI_PIPELINE.md` cites ROADMAP E15.

### E18: hot-file budgets

- **Status:** Core complete; no step open. The budgets are in `.claude/workflow.md` "## Size limits"
  (history: [the log](docs/ROADMAP_LOG.md), 2026-10-30). E18 stays as the `item` of those bullets,
  which collects Trim steps.
- **Gate:** the roadmap at or under its byte budget, with nothing lost (moved text in
  `docs/ROADMAP_LOG.md`) and the ready queue unchanged.

### E19: remote GPU measurement (Modal)

- **Status:** Open (owner, 2026-11-25). Measurements made on another machine are reused today:
  `<stem>_measurements.bin` and its `.l1.json` beside the same file (name and size) skip the
  local analysis. Study:
  [log](docs/ROADMAP_LOG.md) 2026-11-25.
- **Scope (owner, 2026-11-25):** a script outside the shipped binaries and the flags that make it
  safe (a third, `--measure-only`, 2026-12-19). No Modal or Python call inside `mkvdovi` or the
  analyzer; no shared endpoint.
  Pulled forward 2026-12-19 (owner): the Oracle ARM host replaces the RTX 4070 box, so GPU checks
  and conversions run on Modal.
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
- [E19.3][desk] `tools/modal_gpu/mkvdovi_modal.py` (the user's own Modal account): upload the file
  to a Volume, run `mkvdovi --measure-only --hwaccel cuda --require-gpu` there, fetch the two files
  beside the input, check them, delete the upload, then convert locally with
  `--require-measurements`. Gate: `tool:modal_gpu` runs the check and cleanup logic against a
  stand-in Modal package. Needs: E19.1, E19.2.
- [E19.4][owner] One paid T4 run (about $0.10, the owner's account) on an HLG file. Gate:
  `mkvdovi --require-measurements` converts without analysis and its RPU equals a local CPU
  run's; upload, T4 and total times in the log. Needs: E19.3.
- [E19.5][owner] Decide the `rtx-vsr-modal` HDR10-to-DV handoff (`--peak-estimator percentile`,
  `--look auto`, `--require-gpu`): run inside `rtx-vsr-modal`'s Modal GPU worker or locally after
  download; document in `docs/INSTALLATION.md` once settled. Gate: decision recorded here and in
  `rtx-vsr-modal` F8.1. Needs: E19.3.
- [E19.6][desk] Run the CUDA parity gate on Modal from a host without a GPU:
  `scripts/gpu-parity.sh`, `tools/modal_gpu/parity.py`. Gate: it passes from the Oracle host, and a
  deliberately broken kernel fails it.
- [E19.7][desk] User docs lead with Modal: `README.md`, `docs/MODAL.md`, installation and CLI docs.
  Gate: every command runs as written; the owner approves the README. Needs: E19.4.
- [E19.8][owner] Put `corpus/dev`, `corpus/qual` and `rpu-baseline` on Google Drive
  (`mkvdovi-corpus/`) and link them on the Oracle host. Gate: probe `corpus` passes, and one
  development cut reproduces its accepted baseline.

### E20: delivery throughput

- **Status:** Partial: mkvdovi injects the RPU in process (E20.1, [log](docs/ROADMAP_LOG.md)
  2026-11-27); two small steps from the 2026-11-28 review are open (owner, 2026-11-28).
- [E20.2][desk] `--verify` reads the RPU file that the RPU count step (`pipeline/rpu_count.rs`)
  extracted from the same output, which the count then keeps for it, instead of extracting it a
  second time. The count's direct Matroska read (`--dovi-input mkv`) is another reading than
  `--verify`'s ffmpeg pipe, so its file is reused only when it is shown to hold the same bytes;
  without a reusable file `--verify` extracts as now. Gate: a test in which `--verify` after
  the count runs no extraction of its own and still fails on an RPU that differs from the
  expectation; the reused file byte-identical to the one `--verify`'s own pipe writes, on the
  test clips and the episode; the episode's per-step wall time before and after.
- [E20.3][desk] `docs/PERFORMANCE.md` says that on WSL2 the delivery steps follow the latency of
  the Windows drive under `ext4.vhdx`: about 3 ms more per disk request while Windows' drive
  optimizer runs in a maintenance window (measured 2026-11-28; mkvmerge reads in 128 KB requests,
  so the mux slows most), and how to check it. Gate: the note gives the measurement and commands
  that run as written on the WSL host; the November 2026 episode result names the state it was
  timed in.

## Explicit non-goals

- No proprietary Dolby code, LUTs, tone curves, or binary blobs in this repository; see
  [`docs/PROVENANCE.md`](docs/PROVENANCE.md) for the provenance statement and its stated limits.
- No silent peak clamping; suspicious values produce advisory warnings.
- No `cm_analyze` parity claim without reproducible measurements.
- No video encoding in `mkvdovi`. Every path copies the video stream bit-exactly; inputs that would
  need a re-encode (Profile 7 FEL today) are refused.
- No SDR-to-HDR10 pixel expansion; SDR stays refused and belongs upstream (e.g. `rtx-vsr-modal`
  TrueHDR or live playback expansion like `libreelec-CB1`, checked 2026-12-14).
- No Dolby Vision 2 or HDR10+ Advanced output. Both ship on 2026 televisions (since 2026-08), but
  no bitstream or metadata specification is published (checked 2026-11-14). Revisit when one is.

During the `0.x` series, minor releases may include breaking changes under the project's documented
[semantic-versioning](https://semver.org/) policy: the Versions table in
[`docs/RELEASING.md`](docs/RELEASING.md).

## Development principles

- **Three achievements, three kinds of evidence.** Measuring source luminance accurately is shown by
  synthetic ground truth and reference-analyzer scores. Generating valid metadata is shown by
  structural checks on the final muxed file. Better-looking playback is shown only by matched playback
  tests on real hardware. The project has evidence for the first two; claims about the third need WS6.
- **Parity is a benchmark, not proof of better playback.** Matching a reference analyzer's numbers
  does not by itself show that the resulting tone mapping looks better.
- **Correctness before features.** Conversion correctness and playback validation come before new
  capabilities.
- **Delivered output decides the order.** A defect that makes the delivered file wrong for every
  input of a type comes before any accuracy improvement. What counts is the value in the final RPU
  and the pixels a display reconstructs from it, not the value the analyzer measured.
- **The video stream is never re-encoded.** Every `mkvdovi` path copies the video bit-exactly; a
  feature that needs an encode is out of scope.
- **No silent degradation.** A path that produces weaker metadata must be explicit and visible.
- **Source-faithful defaults.** Measured L1 stays the default. Generated 8.1 RPUs are to carry L3
  and the built-in look by default, with an opt-out (owner, 2026-12-07, WS4); other
  display-targeted behavior stays opt-in.
- **Measured research claims only.** Unmeasured expectations, such as the retired "80-90% of FEL
  intent" estimate, are not targets.
