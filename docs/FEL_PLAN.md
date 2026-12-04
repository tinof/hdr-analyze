# Profile 7 FEL: plan for a no-re-encode design

## 1. Status

- 2026-10-03: the BL+EL compositor and its re-encode were removed from `mkvdovi`. A review showed
  that the compositor did not follow the reconstruction specification and produced wrong pixels on
  real discs (section 3).
- `mkvdovi` refuses Profile 7 FEL inputs, with or without `--mdfix`. `inspect` still reports FEL.
  Profile 7 MEL, Profile 8, HDR10, HDR10+ and HLG are not affected.
- 2026-11-12 (owner): offline FEL work reopened. It runs on a local branch beside v0.9.0 and
  re-encodes no test file. FEL code enters `mkvdovi` only after v0.9.0 and after E7.1, E13.12,
  E13.13, E13.14 and E13.16 ([ROADMAP.md](../ROADMAP.md) "FEL: Profile 7 FEL").
- Nothing in this document is implemented. It is the starting point for a later session.
- The earlier research notes (`docs/experimental/`) were removed. Their "80-90% of artistic intent"
  preservation estimate was retracted before removal; no measurement ever supported it.

## 2. Scope decided by the owner

In scope: FEL features that can be delivered **without re-encoding the video**. The base layer (BL)
is copied bit-exactly, the output is a single-layer Profile 8.1 stream, and whatever FEL information
survives is carried in the RPU, the way the MEL conversion already works.

Out of scope:

- Any pixel re-encode of the picture (x265, NVENC or other), and with it dither and encoder tuning.
- 12-bit output. A Profile 8 base layer is 10-bit (the `dolby_vision` crate validates
  `bl_bit_depth_minus8 == 2`).
- Profile 7 passthrough as a product feature.
- Profile 5 output (needs a colour transform and a re-encode; see R2 in the roadmap).

A general lossless conversion does not exist: FEL carries residual video samples and Profile 8.1 has
no enhancement-layer stream. Every candidate below is an approximation, and its cost must be
measured per title.

## 3. What the removed implementation got wrong

Checklist for any future reconstruction code, including analysis-only code. Clauses refer to ETSI
GS CCM 001 V1.1.1. "Measured" means measured in the review against a specification-literal integer
model; a replica of the removed code matched the release binary bit for bit.

| # | Defect in the removed code | Specification |
|---|----------------------------|---------------|
| 1 | Polynomial: only the linear term was scaled correctly. `c0` was added in 10-bit code units (about 1024 times too small); the second-order term lacked the division by 2^BL_bit_depth. | 5.4.2.3.2: terms are `coef[i] * (s^i << (20 - i*BL_bit_depth))`, result `>> (4 + coeff_log2_denom)` |
| 2 | MMR: constant about 1024 times too small; cross terms normalised by `coeff_log2_denom` where the BL bit depth is required, so they were effectively zero; order-2 and order-3 terms were always zero at denominator 23, and their term set was wrong (the specification uses the squares and cubes of the seven order-1 terms). | 5.4.2.3.3 |
| 3 | Pivots were used as read. They are delta-coded, the `dolby_vision` crate (3.4.0) returns the coded values, and they must be accumulated. With real luma pivots every sample of 128 or more selected the last piece. | 5.3 (`pivot_value[cmp][i] = pivot_value[cmp][i-1] + pred_pivot_value[cmp][i]`) |
| 4 | Polynomial curves on chroma were skipped (passthrough). | 5.4.2 |
| 5 | No clamp of the inputs to `[pivot_value[0], pivot_value[last]]`. | 5.4.2 |
| 6 | Chroma pieces were selected with the luma sample; each component must use its own sample. | 5.4.2 |
| 7 | The prediction was cut to 10 bits before the residual was added, and the output was 10-bit. The specification keeps a 16-bit mapped BL, adds the residual, and reconstructs at `hdr_bit_depth` (12). | 5.4.2, 5.4.3.3 |
| 8 | MMR luma input used a 2x2 box mean; the specification filters `[1 2 1]` horizontally and averages two rows. | 5.4.2.3.3 |
| 9 | EL upsampling used a centred lanczos filter and floored the result; informative Annex B defines an integer filter whose even output samples are co-sited horizontally. | Annex B.3 (informative) |
| 10 | The unit tests encoded the wrong convention (coefficients pre-scaled to match the code), so they passed. | n/a |

Measured size:

- Seven of eight Profile 7 FEL test cuts use order-3 MMR chroma on every frame. On real BL pixels
  the removed code missed the specification prediction by a mean of **69 to 534 10-bit codes** in
  chroma, mostly clipped to 0 or 1023: a gross colour cast.
- Luma on the same cuts: the `c0` defect moved the frame mean by 0 to 11.4 codes; the pivot defect
  alone caused up to 25.6 codes and touched 351 to 1458 frames per cut.
- The eighth cut has the identity mapping on all three components and was unaffected in prediction.
  It is the control clip for the NLQ and upsampling path.
- Small next to the above, in 12-bit codes: item 7 mean 0.5 to 1.0; item 8 mean 0.02 to 0.20; item
  9 mean 0.5 to 4.7 with a bias of -0.4 to -0.5 from the floor.

What was right and can be reused as knowledge: the `NLQ_LINEAR_DZ` dequantisation matched 5.4.3.2
line by line, and the final rounding matched 5.4.3.3 apart from the output depth.

Rules that follow: test vectors come from the specification, never from the implementation; the
ETSI integer form is the reference (it agreed with a float evaluation within 0.3 codes); an
unsupported mapping state is an error, never a silent identity.

## 4. Measured facts about real FEL streams

From the eight Profile 7 FEL test cuts and one MEL title, all frames unless stated.

- Header: BL and EL 10-bit, reconstructed signal 12-bit, `coeff_log2_denom` 23,
  `el_spatial_resampling_filter_flag` set, residual enabled.
- Luma mapping: 8 linear pieces, cumulative pivots 0, 128, ..., 1023. No second-order term on any
  of 81,368 pieces. Many pieces have a non-zero `c0`.
- Chroma mapping: one piece, order-3 MMR, constant near -0.145 (normalised).
- NLQ: linear dead zone, offset 512, slope 2^-12, threshold 0, `vdr_in_max` 0.125. One EL step is
  about 0.25 10-bit codes; the residual range is about ±128 10-bit codes.
- A non-zero EL code is dequantised at the middle of its step. With `r` the code minus the offset,
  the residual before rounding is `sign(r) × (|r| − 0.5) × 0.25` codes at these parameters, so
  `r = ±1` is ±0.125 and `r = +2` is +0.375. Two composers, read on 2026-12-04, form the same
  `2 × |r| − 1` and round it differently into the 12-bit signal:
  - DoViBaker `ab31fed` (`DoViBaker/DoViProcessor.cpp`, `nonLinearInverseQuantization` and
    `signalReconstruction`) adds the residual to a 16-bit prediction and rounds the sum half up.
    On an integer prediction `r = +1` and `+2` add 1 and 2 codes at 12 bits; `r = −1` and `−2`
    add 0 and −1.
  - AetherEngine `9a7808b5` (`DoviResidualSurvey.inverseNlq`) cuts the size to whole 12-bit
    codes first: `r = ±1` adds 0 and `r = ±2` adds ±1. Its test `FelCurveTests.swift` pins 513 to
    0 and 514 to 1.

  Which rounding the specification means is for the reference reconstruction of section 6 to
  settle.
- FEL can end inside a file. One sampled retail title is FEL for its first 138.6 s and MEL at every
  point sampled after that (2026-11-29). So a file must be classified from all of its RPUs.
  `mkvdovi` does not do that. For a Profile 7 record, `metadata/format.rs` `probe_rpu_kind`
  classifies the first RPU of a 20 s window that starts at 60 s (`rpu_check::extract_rpu_sample`,
  `ffmpeg -ss 60 -t 20`), or the first RPU of the file when that window cannot be cut. That title
  is refused as FEL because 60 s lies inside its FEL part. A file whose FEL ends before 60 s, or
  starts after that window, would take the MEL path (read from the code, not tested).
- Share of frames whose luma mapping is the identity: 0% to 53% on the seven cuts with a real
  mapping, 100% on the control cut. So on many frames the BL and the reconstruction differ in level
  before any residual is added.
- The specification prediction of chroma stays within a mean of 0.2 to 2.8 10-bit codes of the BL
  chroma (28 plane-frames).
- One cut signals `chroma_location = topleft` in both layers. Annex B's vertical chroma filter
  assumes centred chroma. Which siting the EL encoder used is not determined.
- Authored metadata: CM v2.9 on all nine RPUs, no L3, no L8. L2 trims on the FEL cuts are typically
  100 to 400 codes from neutral (2048); one cut has no L2. L4 is on every frame. L1 is constant
  inside a shot. L1 minima above 12 codes occur (up to 251). L5 is missing on three cuts.

### Upper bound of a value mapping (2026-11-29, two sampled titles)

Luma only, in 10-bit codes, on slices of about 16 MB spread over two retail FEL titles that are not
in the eight cuts above. This is a screening measurement. It does not use the reference
reconstruction of section 6 and passes no gate of section 7.

Titles A, B and C of this section are FEL titles. They are not the titles A and B of
[`VALIDATION.md`](VALIDATION.md) section 7.

Method: `dovi_tool` 2.3.4 `demux` and `export`, both layers decoded with FFmpeg, up to 3 frames per
slice. The EL was enlarged 2x by sample repetition (not Annex B), and one EL step was taken as 0.25
codes. That leaves out the half step of the rule above, so every non-zero sample is 0.125 codes
too large in size. Every RMS and every mean of this subsection, the bullets included, is therefore
within 0.125 codes of the value before rounding, and within 0.25 of what either composer above
gives. Nothing was measured again, and the explained shares were not recomputed. The
reconstruction is the authored luma curve plus the residual. The bound is the best free
function of the BL value per frame. On this reconstruction an 8-piece curve scores the same or worse.
Each table cell is the minimum to maximum over slices of a mean of up to 3 frames. The explained
share is scored on blocks that were held out of the fit; the RMS rows are in-sample.

| | Title A (detail type) | Title B (level type) |
|---|---|---|
| Slices | 6 | 5 |
| Luma mapping | identity | 8 linear pieces; identity on 4 of 15 scored frames |
| Chroma mapping | one polynomial piece (identity where read) | order-3 MMR |
| Residual RMS | 1.89 to 3.06 | 3.10 to 16.38 |
| Mean change, BL to reconstruction | about +0.5 | +4.2 to +15.9 |
| Residual energy a function of BL luma explains | 3% to 9% | 73% to 98% |
| RMS error of (a), identity | same as the residual | 4.78 to 16.38 |
| RMS error of (b), authored mapping | same as (a) | 3.10 to 16.38 |
| RMS error left by the ideal luma function, bound for (c) | about 1.8 to 3.0 (derived) | 1.01 to 2.54 |

- Title A: the mapping was read on 1193 frames at 25 points. The luma mapping is the identity on
  all of them, so (a) and (b) are equal. The 3% to 9% is almost all the constant half-code offset.
  A function of luma and chroma value explains no more than one of luma alone. In the slice viewed
  as an image, the residual is grain and fine detail, uncorrelated with BL luma (0.008). Title A
  resembles the control cut.
- Title B: the residual raises luma by 2.7 to 15.9 codes on average, on top of the authored curve.
  - On four of five slices (b) keeps 73% to 100% of the RMS error of (a). The 100% slice has an
    identity curve, so there (b) equals (a).
  - On the fifth slice (b) keeps 26%: the curve adds 8.9 of the 11.7 codes.
  - The bound for (c) is 1.9 to 7 times lower than (b) on all five slice means. A constant per frame
    alone leaves an RMS of about 1.0 to 4.3 codes.
  - Single frames range wider. The in-sample explained share is 52% to 99%, the RMS left by the luma
    function is 0.78 to 3.58, and (b) is 1.4 to 9.9 times that.
- Limits:
  - Chroma was not measured on title B, and not as a reconstruction on either title.
  - The bound is fitted per frame, so its stability between frames is unknown.
  - Sample repetition overstates the RMS floor. Centred bilinear enlargement lowered it on all 15
    title B frames, by 5% to 27%. So the bound holds for the sample-repetition reconstruction
    only. Title A was not measured again.
  - The BL-to-EL frame alignment check was inconclusive on title A (equal frame counts, flat
    correlation). On title B it peaked clearly at shift 0 on three of five slices.

### A title whose FEL is a constant plus texture (2026-12-04, title C)

Two episodes of one retail series, in 10-bit codes. The residual is the value before rounding,
with its half step (the NLQ bullet above). Same kind of screening as above: 16 MB slices at 8
points per episode, 3 frames per slice, 48 frames in all. It uses no reference reconstruction and
passes no gate of section 7.

Method: the residual is measured on the EL's own 1920x1080 grid (960x540 for chroma), so nothing
is enlarged. The BL is averaged down to that grid. "After a constant" removes the frame mean. "After
a fit" is a least-squares fit of the residual on the BL values of the same site: order 3 over
(Y, Cb, Cr) with cross terms, 22 terms, refitted for every frame and scored in-sample. That is more
freedom than one MMR piece of an 8.1 RPU has. Ranges are over single frames.

| | Episode 1 | Episode 2 |
|---|---|---|
| RPUs read (at 8 points from frame 0) | 409 | 315 |
| Mapping, all three components | identity on every RPU | identity on every RPU |
| EL bit rate per slice (BL) | 1.1 to 5.5 Mbit/s (35 to 82) | 3.0 to 6.6 Mbit/s (44 to 81) |
| Luma residual, mean | +0.40 to +0.49 | +0.35 to +0.50 |
| Luma residual RMS | 0.45 to 1.57 | 0.53 to 1.55 |
| Luma RMS after a constant | 0.20 to 1.49 | 0.29 to 1.48 |
| Luma RMS after a fit, gain over the constant | at most 0.002 | at most 0.003 |
| Luma RMS of 16x16 BL-pixel block means, after a constant | 0.09 to 0.31 | 0.13 to 0.30 |
| Cb residual, mean | +0.40 to +0.46 | +0.35 to +0.55 |
| Cb RMS, then after a constant | 0.49 to 1.60, then 0.23 to 1.53 | 0.57 to 1.61, then 0.41 to 1.56 |
| Cr residual, mean | +0.35 to +0.46 | +0.31 to +0.49 |
| Cr RMS, then after a constant | 0.46 to 0.85, then 0.21 to 0.72 | 0.51 to 1.36, then 0.34 to 1.28 |
| Chroma RMS after a fit, gain over the constant | at most 0.023 | at most 0.027 |
| Share of luma samples with a zero residual | 1% to 7% | 2% to 9% |
| 99th percentile of the luma residual size, per frame | 1.1 to 5.4 | 1.4 to 6.1 |

- The RPUs are the same kind on both episodes: one polynomial piece of order 1 per component with
  coefficients 0 and 1, no MMR, one NLQ parameter set (the one of the list above), CM v2.9 with L1,
  L4 and L6 on every RPU, L2 for a 100-nit target on 505 of 724, and no L5.
- Candidates (a) and (b) are equal here, because the mapping is the identity. Their error is the
  residual row.
- In this measurement the constant is the only part a value mapping carried. After it, the 22-term
  fit lowers the RMS by at most 0.003 codes on luma and 0.027 on chroma. If the layers were paired
  correctly (see Limits), the rest is texture: its block means are small, and it differs between
  samples with the same BL values. Only a composition of both layers at playback can show such
  texture, which is outside this document's scope (section 2).
- The constant looks like a rounding offset, not a grade. It is nearly the same on all three
  components and on every frame. The mean is +0.38 to +0.53 in each of five BL luma bands, the
  band below code 68 included (3,327 and 7,770 samples). No frame with pure black was sampled.
  The most common luma code is `r = +2` (58% and 45% of the samples of the two episodes).
- The size of the constant depends on the rounding. Over all sampled frames of an episode, from a
  histogram cut at ±16 steps, the luma mean is +0.42 and +0.43 before rounding. With DoViBaker's
  rounding it is +0.54 and +0.55, with AetherEngine's +0.31 and +0.33. Before rounding, `r = +2`
  is 1.5 codes at 12 bits, the mean distance between a 12-bit value and the same value cut to 10
  bits. That match does not hold under either composer's rounding.
- The texture is partly stable in time. The correlation of the luma residual with the next frame's
  is 0.00 to 0.62 per frame.
- The EL is a small stream, 1.1 to 6.6 Mbit/s. Encoding the decoded EL again as 8-bit H.264
  (x264, one reference frame, no B-frames) takes more bits and loses texture: 5 to 23 Mbit/s at
  CRF 20 with an error of 0.16 to 0.39 codes RMS, and 47 to 180 Mbit/s lossless.
- Limits:
  - Frame alignment is not shown. The correlation between BL edge strength and residual size is
    0.19 to 0.47 at shift 0 and similar at shifts of one and two frames (the largest lead over
    shift 0 is 0.18); the peak is at shift 0 on 17 of 48 frames. A wrong pairing would not change
    the residual's size or the constant, but it would hide a dependence on BL values.
  - The fit is in-sample and per frame. BL chroma was read at its own sample positions without a
    siting correction.
  - The slices were chosen by file position. No scene was picked by content.
  - Two episodes do not describe the series.
  - Whether a difference of this size is visible was not measured. A perceptual score against the
    reference reconstruction of section 6, such as Delta E ITP, would say.
  - Bit rates are slice bytes over decoded frames at 23.976 fps, so they are approximate. The
    H.264 error is over all three planes.

## 5. Candidate designs

All four keep the BL bit-exact. None is chosen yet.

### a. Authored RPU converted to 8.1, mapping removed (FEL handled like MEL)

`dovi_tool` mode 2 on a FEL RPU sets the mapping to identity, disables the residual and keeps all
display-management metadata. Verified mechanically in the review with `dovi_tool` 2.3.4.

- Keeps: authored L1, L2, L4, L5, L6, scene flags; BL pixels.
- Loses: the whole reconstruction (mapping and residual).
- Risk carried over from the former roadmap item F2 (now the FEL item): metadata authored
  for the reconstructed picture can give wrong brightness on some titles when the EL is dropped.
  Section 4 adds that the luma mapping is not the identity on many frames.
- Measure first: per title and per shot, the distance between BL L1 and reconstruction L1 (max and
  avg), and the BL-to-reconstruction picture distance.
- Device risk: low. It is the stream type the MEL path already produces.

### b. Authored prediction mapping kept in the 8.1 RPU, residual dropped

Conversion in the style of `dovi_tool` mode 5 (8.1 with the mapping preserved): polynomial and MMR
stay, NLQ is cleared.

- Keeps: the global part of the reconstruction that the disc encoder fitted, plus the authored
  metadata as in (a).
- Loses: the residual.
- Open questions: does a Profile 8.1 device apply a non-identity mapping; does the stream meet the
  profile constraints; what does the output bit depth become; does the HDR10 fallback (which sees
  only the BL) stay acceptable.
- Measure first: distance of (b) to the reference reconstruction against the distance of (a).
- Device risk: high until tested on the target player. `dovi_tool` removes the mapping for FEL in
  mode 2 on purpose.

### c. A new global mapping fitted per frame or scene (former roadmap item R1)

Fit the best mapping the 8.1 RPU can express (8-piece polynomial on luma, order-3 MMR on chroma)
from the BL to the reference reconstruction.

- Principled limit: the 8.1 mapping is a function of pixel value and the residual is spatial. Two
  pixels with the same BL value that need different outputs cannot be separated (the "collision"
  test of the old notes). Where the disc encoder fitted a global part, the possible gain
  over (b) is only what a refit can still capture.
- The gain depends on the title and the scene (section 4, luma only). On title A a luma refit has
  almost nothing to capture, if the layers are aligned; chroma was not measured. On four of five
  title B slices the authored curve left most of the level change in the residual. On the fifth it
  carried most of it. The share of the residual that a function of the BL value explains is what
  separated the two titles.
- On title C the screening fit found nothing for a refit beyond the constant offset: a 22-term fit
  over all three BL components gained at most 0.027 codes over a constant (section 4). That fit is
  per frame and in-sample, and it holds only if the layers were paired correctly, which the
  measurement does not show. The constant is about 0.3 to 0.55 codes, depending on the rounding,
  and looks like a rounding offset. Carrying it is a choice, not a gain that was shown.
- Measure first: explained variance of the refit over (b), before and after coefficient
  quantisation.
- Device risk: as (b), plus fitted coefficients outside what authored streams use.

### d. Decision support per title

Report residual statistics so the user can see what dropping the layer costs: share of samples with
a non-zero residual, RMS in 12-bit codes, split between low and high spatial frequency, and the
L1 distance from (a). This changes no output and is useful with any of a to c.

The three sampled titles suggest what separates them (section 4): whether the mapping is the
identity, the constant part of the residual, and the share a function of the BL values explains.
FEL can end inside a file (section 4), so a report built from one sampled RPU would misdescribe
such a file.

## 6. What must exist first

An analysis-only, specification-literal reference reconstruction:

- Integer arithmetic, ETSI GS CCM 001 5.4.2 to 5.4.3, Annex B upsampling, 12-bit output.
- Probably a tool crate outside the workspace (like `tools/l1_diff`), not part of `mkvdovi`.
- It measures candidates a to d. It never produces delivered pixels.

Validation, in this order:

1. Hand-calculated basis vectors from the specification, one per term of section 3. Example at
   denominator 23 and `s = 512`: polynomial (0.01, 0.98, 0.01) gives 32931 at 16 bits; MMR constant
   0.01 gives 655; a `s0*s1` coefficient of 0.5 gives 8192.
2. The oracle found in the review: on real frames the chroma prediction stays within about 0.2 to
   2.8 10-bit codes of the BL chroma. It needs no EL decode.
3. The control cut (identity mapping, NLQ active) to test NLQ and upsampling apart from prediction.
4. Cross-checks against libplacebo's FEL composition, DoViBaker and vs-nlq, with versions pinned.
   libplacebo works in float at 4:4:4, so a tolerance must be set first; whether 4:2:0 against
   4:4:4 differs by more than about 1 LSB on real content is unverified. DoViBaker is an integer
   composer with its own EL filters. AetherEngine (section 9) follows DoViBaker's phases with a
   bilinear filter, and its bit-exactness tests compare its GPU kernels with its own CPU model, so
   it is not an independent oracle. At `9a7808b5` (2026-12-04) its EL chroma uses the Annex B.3
   default filter instead, and its documentation reports chroma within one 12-bit code of a
   specification-written integer model of its own on all but 3 samples of its corpus.

Open points: Annex B is informative, so a hardware decoder may use another filter; the chroma
siting question of section 4; frame alignment between BL, EL and RPU must be checked, not assumed
(AetherEngine pairs the layers by POC display slot, because the two layers' GOPs can differ).
Nothing published validates a FEL reconstruction bit-exactly against Dolby hardware.

EL siting in open-source composers (read from source on 2026-10-19). They disagree on the EL luma
grid; the RPU carries no siting, only `el_spatial_resampling_filter_flag`.

| Composer | EL luma grid relative to the BL | EL chroma |
|---|---|---|
| DoViBaker `ffba398`, `include/DoViProcessor.h:215-238` | texel-centre on both axes (spline16 at phases 0.25 and 0.75) | co-sited with the top-left luma sample on both axes (even output = source sample) |
| libplacebo `ccb74c6`, `src/renderer.c` `sample_el()` (comment at 1602-1609) | "left": co-sited horizontally, centred vertically, "for all the samples" (no metadata) | the stream's chroma location, "most likely top-left for all UHD HEVC content" |
| AetherEngine (docs, section 6.2) | DoViBaker's phase, one bilinear fetch | DoViBaker's phase, one bilinear fetch; at `9a7808b5` the Annex B.3 default filter (vertical centred, horizontal co-sited) |
| ETSI GS CCM 001 Annex B (informative) | even output samples co-sited horizontally; agrees with libplacebo | vertical filter assumes centred chroma (section 4) |

DoViBaker's source keeps the filters of the original paper commented out, with the note that they
"seem to assume center-left chroma location which is actually incorrect for hdr sources". The
reference reconstruction must make EL siting a parameter and score each variant against the
oracles, not pick one.

The `dolby_vision` crate 3.4.0 stops with `unimplemented!` on a polynomial piece with
`poly_order_minus1 == 0` and `linear_interp_flag` set (parser `src/rpu/rpu_data_mapping.rs:415`,
writer `:230`). Under the workspace's `panic = "abort"` that ends the process: no `Result` reaches
the caller, and the crate's C API (`capi.rs`) has no `catch_unwind` either. Any code that parses
authored FEL RPUs needs a pre-scan for this case; mkvdovi parses source RPUs through the pre-scan
in `mkvdovi/src/rpu_guard.rs` (ROADMAP E15.1). AetherEngine also
reports a crash in libdovi's writer on curves that mix polynomial and MMR pieces, and rejects such
RPUs before libdovi sees them. No such RPU was found on the test cuts.

## 7. Decision gates

Thresholds are fixed before each scored run.

1. **Reference validated** (section 6). Stop: no agreement with the specification vectors and the
   oracle. Without a trusted reference no later number means anything.
2. **Cost of (a)** on all FEL test cuts, with the statistics of (d). Stop for b and c: (a) is
   within the fixed tolerance on every cut; then FEL is handled like MEL and (d) is the feature.
3. **Device feasibility of a non-identity mapping in Profile 8.1** on the target player, with a
   synthetic stream whose mapping has a known visible effect. Stop for b and c: the device ignores
   or misrenders the mapping, or the stream fails profile validation. Evidence for the LG OLED C9
   (2026-11-04, P14 in [`ROADMAP_LOG.md`](ROADMAP_LOG.md)): an 8.1 canary with both chroma constants
   shifted turned the picture green in Wholphin and Nuvio over Jellyfin, so the C9 applies a
   non-identity 8.1 mapping. The precision of an arbitrary mapping is not shown, so this gate stays
   open; the 2026-11-12 reopening covers offline work only.
4. **(b) against (a)**. Stop for b and c: (b) is not closer to the reference than (a), or it is
   worse in any important scene.
5. **(c) over (b)**. Stop for c: the refit explains little of the remaining error, or the gain
   disappears after quantisation.
6. **Real playback** of the chosen candidate against dual-layer playback of the disc, with the
   chain recorded. Stop: instability (hue or luma pumping) or a result worse than (a).

A candidate becomes a default only after gate 6. Until then FEL inputs stay refused, or (a) is
offered as an explicit opt-in with the measured cost shown.

## 8. Metadata questions for any candidate

- **Keep authored L1 together with authored trims and L4.** Measured on the BL: the analyzer's
  averages are 24 to 169 codes below authored on one cut and up to 538 to 987 codes below on
  others, and the shot structure differs (7 analyzer scenes against 32 authored shots on one cut).
  Trims were authored against the authored L1 and shot boundaries; new L1 with old trims applies a
  correction to a curve it was not made for. Use analyzer L1 only where no authored metadata exists.
- **Generator clamps do not apply to a carried RPU.** `dovi_tool generate` clamps L1 (min at most
  12, max at least 2081, avg floor), writes no L4, keeps only one sampled L5 for the whole file,
  and takes L6 from the container. A converted RPU keeps the authored values, including L1 minima
  above 12.
- **CM version.** The discs are CM v2.9. Decide whether to keep v2.9 as authored or add the tool's
  CM v4.0 levels (L9, L11) without touching authored levels.
- **L5.** Missing on some discs. Decide whether to add a measured L5 to an otherwise authored RPU.
- **What `--mdfix` means for FEL.** It exists for unreliable authored metadata, so copying the
  authored L1 back defeats it; regenerating from the BL discards trims and L4 and describes the BL,
  not the reconstruction. Unresolved. Targeted repair of single levels is the likely direction.
- **`--verify`** must check the frame count of a carried RPU against the video track, as it does
  for generated RPUs.

## 9. Prior art and references

- ETSI GS CCM 001 V1.1.1, composer and metadata syntax:
  <https://www.etsi.org/deliver/etsi_gs/CCM/001_099/001/01.01.01_60/gs_ccm001v010101p.pdf>
- ETSI TS 103 572, the public text of the ST 2094-10 metadata syntax (absent L2 fields are
  inferred as 2048):
  <https://www.etsi.org/deliver/etsi_ts/103500_103599/103572/01.02.01_60/ts_103572v010201p.pdf>
- libplacebo FEL composition (float, 4:4:4):
  <https://github.com/haasn/libplacebo/blob/c42968d8616a1d1c8ad5f4f1a8d6f5a9cb396e56/src/shaders/colorspace.c>.
  The EL upscaling and its siting comment are in `src/renderer.c` `sample_el()`: the EL luma grid
  is co-sited horizontally and centred vertically "for all the samples", with no metadata to say
  so; the EL chroma follows the
  stream's chroma location (table in section 6). libplacebo's tone mapping changed on 2026-09-30,
  so any comparison must pin the version.
- DoViBaker, an integer BL+EL+RPU composer (AviSynth/VapourSynth) with its own EL upsampling
  filters: <https://github.com/erazortt/DoViBaker>. Its EL siting differs from libplacebo's
  (section 6).
- AetherEngine, a player engine for Apple platforms that composes Profile 7 FEL on the GPU at
  playback and presents the result with a per-frame mode-2 Profile 8.1 RPU (identity mapping,
  authored L1/L2/L5/L8/L9/L11 kept), which tvOS applies as Dolby Vision display management:
  <https://github.com/superuser404notfound/AetherEngine/blob/main/docs/dolby-vision-fel.md>. Its
  default route converts with mode 2 and drops the EL ("lossless for MEL and loses the residual for
  FEL"), as candidate (a) does. It writes no file, so it is prior art for the reconstruction and
  for carrying authored metadata, not for this scope. Its device evidence uses an identity mapping
  and says nothing about gate 3. Its own documentation says bit-exact output cannot be claimed.
  Useful details: a 1024-entry luma prediction table per frame when luma is polynomial; MMR luma
  input `[1 2 1]` around the even column, two rows averaged, as in section 3 item 8; a missing or
  CRC-failed RPU borrows the previous RPU's parameters for at most 3 frames; `use_prev_vdr_rpu_flag`
  is resolved in decode order at demux; a 4-tap Catmull-Rom EL upsampler lowered the per-pixel
  error spread against DoViBaker by only about 0.7% on luma.
- AetherEngine 7.61.0 (2026-11-08, `DolbyVisionFelCurves`, off by default) also ships candidates
  (b) and (c) during playback (the same document, section 7). Its 8.1 conversion keeps the
  stream's luma polynomial and MMR chroma and adds a luma curve per scene: a least-squares fit of
  the mean inverse-quantised luma residual over base-layer luma, on the stream's own pivots. It
  reports a median Delta E ITP against its own composed picture of 2.46 → 1.49, 8.90 → 0.81 and
  4.83 → 2.10 on three samples; its device evidence is tvOS and macOS. Read at `578bec3d`
  (`Sources/AetherEngine/Video/FelCurves/`): the fit samples one picture per scene, the first, and
  fits each piece on its own; the code holds no continuity constraint between fitted pieces and
  no limit on black lift or peak. Its reference is its own composer, whose tests still pin the
  rounding difference found on 2026-11-05 ([`ROADMAP_LOG.md`](ROADMAP_LOG.md)). The engine is
  LGPL v3, so the method can be compared but no code is copied. A candidate (c) fit can be scored
  against this one-picture fit on the same cuts.
- AetherEngine at `9a7808b5` (2026-12-04, after 7.78.0), read from its documentation,
  `Sources/aetherctl/` and `Probes/DolbyVisionPulse/`:
  - The fold now checks each scene's curve at every later keyframe. It fits a second curve on
    that keyframe alone and continues from it when the bias of the old one exceeds 8 codes at 12
    bits. Light that changes between two keyframes is still missed; its documentation gives one
    flash that stays at a Delta E ITP of 7.70.
  - It reports frame means of Delta E ITP against its own composed picture on nine clips. With
    the stream's mapping kept and the residual dropped, as in candidate (b), the medians of six
    clips are 2.96 to 26.30. With the fold they are 0.84 to 2.85. On three more clips the FEL
    barely changes the picture (0.15 to 0.20) and the fold changes nothing. The fold is worse
    than the mapping on 102 of 6,205 frames, on 101 of them by at most 0.04.
  - It folds luma only. On three titles the chroma residual added nothing over the stream's MMR.
  - `aetherctl elsurvey` prints per-title residual statistics like those of candidate (d): mean
    size and signed mean, the 99th percentile, the share of pixels moved by at least one 10-bit
    step, and the change in nits at the average level and at the peak.
  - Its pulse probe holds the pixels constant and switches only the RPU between two states every
    72 frames. A camera then shows whether the display applies the metadata. Its authors report
    that an Apple TV 4K into an LG C1 does. The method fits gates 3 and 6; the result says nothing
    about this project's player and display.
- vs-nlq, integer NLQ step on an already mapped 16-bit BL: <https://github.com/quietvoid/vs-nlq>
- `dovi_tool` conversion modes (mode 2 removes the mapping only for FEL and keeps it for MEL; mode
  5 converts to 8.1 with the mapping preserved; read from the crate source, mode 5 not run in the
  review): <https://github.com/quietvoid/dovi_tool>
- Open-source player work that composes FEL on the GPU and sends a Profile 8.1 RPU that keeps the
  authored L1/L2: <https://github.com/djnice/CoreELEC/releases/tag/dv-fel-s5-20260930>. A port of
  the libplacebo composition to FFmpeg tone-map filters:
  <https://github.com/jellyfin/jellyfin-ffmpeg/pull/774>. Both re-create the picture at playback;
  they are prior art for the reconstruction and for carrying authored metadata, not for this scope.
- Dolby Vision UHD Blu-ray authoring workflow guide (public; MEL has zero residual, FEL non-zero):
  <https://professional.dolby.com/siteassets/pdfs/dolby_vision_uhd_bluray_authoring_workflow.pdf>

[`PROVENANCE.md`](PROVENANCE.md) applies: public standards and open-source code only; no Dolby tool
output is used to derive or tune anything here.
