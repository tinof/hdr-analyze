# HLG grading for Shield Pro, Nuvio and LG C9

Proposed implementation and review plan, 19 December 2026. It is background for the HLG steps. Where it
differs from the [roadmap](../ROADMAP.md) or the [HLG trials](ROADMAP_LOG.md#hlg-trials) log, those win:
WS4.11, for example, no longer has an 8.1 control. The deterministic variants of step 3 are now WS4.20
(L3) and WS4.13 (auto), the preview of step 4 is WS4.21, the comparison with Claude is WS4.22 and the
metadata audit is WS4.23. The roll-out belongs to the subtitle add-on's roadmap.

Keep the HLG video unchanged and the current measured Profile 8.4 manifest as the default. The deliverable is a reproducible, display-tested metadata grade. A studio master and Dolby's proprietary display mapping are unavailable.

## Evidence and regression cases

The two stored Sweetpea S02E02 manifests, from two releases of the episode (A and B), each have 66,208 pictures, 744 shots, measured MaxRGB-domain analysis, BT.2100 composer, CM v4.0, V29 L1 average policy, and no look. Treat these as two packaging cases for one episode. Keep separate source identities.

Count frames from each shot start up to the next start or picture count. Compare measured codes with dovi_rpu_builder/src/builder.rs before applying offsets.

| Expected L1 change | Shots | Frames | Runtime by frame count |
|---|---:|---:|---:|
| Average below 819 | 279 | 27,436 | 41.4% |
| Maximum below 2081 | 75 | 5,229 | 7.9% |
| Minimum above 12 | 744 | 66,208 | 100% |

These are predicted writer changes. They establish neither crushed shadows nor a need to brighten every shot. The shot average code and mean linear luminance over the picture are different quantities. Do not infer the auto look's dark weight from these manifests alone.

At zero-based shot starts 248, 6359 and 66158 the measured (average, maximum) pairs are (62, 62), (131, 406) and (62, 62). The HDR10 fit max(avg, round(595 + 0.51 × avg)) would overshoot each measured maximum. Make these three small numerical fixtures permanent. Add a true zero frame, a fade, a bright flash, a saturated sign, daylight faces and moving highlights from a second, brighter HLG title.

## Implementation order

1. **Prove the playback path first (hdr-analyze WS4.11 and Nuvio).** Identify the installed APK revision, pinned native builder and actual TV-led or player-led output mode. The local detached Nuvio checkout is insufficient evidence of the installed player. Generate short identical repeating HLG segments with neutral, L3-only, L8 power-only and L8 saturation-only intervals. Include an obvious L1 control and an 8.1 positive control. Test all relevant preset targets together before isolating 100 and 600 nits. Use a known injected file and then the same sequence via the manifest. Compare decoded RPU blocks by presentation time, including after seek. Log manifest key, accepted profile, injected picture counts and bypass reasons. Lock TV settings and camera exposure or use a meter. Require repeatable changes synchronized to the pulses. If only one block works, pursue only that block on this chain. If neither works, diagnose player versus display and retain measured output. A manifest GET or DV badge alone cannot pass.
2. **Measure HLG correctly (WS4.12).** In hdr-analyze, extend sidecar luminance to HLG using the selected 8.4 composer reconstruction and active-area linear BT.2020 luminance. Compare CPU reference and CUDA on ramps, neutral patches, saturated patches and letterbox bars. Record mapping version, reference peak, crop and sampling. Invalidate incompatible sidecars, including cached HLG runs missing luminance. Test both composers, first and last shots, video range and chroma alignment. Run scripts/cuda-parity.sh. Preserve PQ results and measured HLG L1.
3. **Implement deterministic variants (WS4.13).** In mkvdovi/src/look and manifest generation, permit explicit generated 8.4 CM v4.0 trials only. Keep off byte-identical. First test L3 = measured minus actually written L1 for all three fields, limited to representable offsets. Reconstruct the quantized result and require ordered min ≤ avg ≤ max. For invalid creative fits revert to measured correction, then neutral if needed, recording the reason. Never brighten black by applying the PQ intercept. Compare corrected L3 with a second variant adding bounded L8 power and saturation. Start with neutral and half the existing PQ strengths, then test full strength only if warranted. Use actual luminance, protect fades and avoid a visible change of grade between matching shots. Keep unused controls neutral. Validate every generated frame with mkvdovi --verify and compare the manifest-built RPUs against conversion, including open GOPs, leading pictures, seeks and variable timestamps.
4. **Extend the preview separately.** [Commit 89d8592](https://github.com/tinof/hdr-analyze/commit/89d8592aab4aaee6f5fdf8c1e23b4c72d874d292) adds proxy-v1 and a blind viewer. tools/display_sim/src/preview/inputs.rs still rejects 8.4. Reconstruct composer-matched pictures before applying the existing preview curve. Check decoded patches against the measurement reference. Reject mismatched sources, composers, timing and unsupported controls. Preserve the open-curve control and display-response disclaimer. Run the tool:display_sim gate. The hardware trials can proceed independently.
5. **Add Claude after deterministic validation (WS4.14).** Extend scripts/look-advisor to accept validated HLG sidecars and generate color-managed contact sheets from the same reconstruction. Sample by scene and luminance, including extremes and transitions. Supply measured versus written statistics and explicit HLG bounds. Claude proposes validated look parameters. Rust computes the per-shot words. Reject invalid, stale or mismatched proposals. Record model, cost, parameters, fallback and final manifest identity. In the add-on, scripts/dv_worker.py must opt into an initial HLG auto manifest before scripts/dv_look.py can request advice. Gate HLG advice separately so deterministic experiments cannot trigger spending. Test disabled, timeout, malformed output, failed rebuild and successful advice. Keep validated auto on advisor failure and measured output on analysis failure. Verify the served manifest matches the report.
6. **Roll out one release at a time.** Keep candidates outside the live one-file-per-key store. Test the deployed reader's profile and look validation before promotion. Preserve the old bytes for rollback, invalidate player caches and verify the fetched digest. Regrade release A first, then verify release B independently. Do not change global defaults or trigger library-wide paid reruns without owner approval.

## Metadata scope

Use [Dolby's level definitions](https://professionalsupport.dolby.com/s/article/Dolby-Vision-Metadata-Levels) alongside [`RPU_BUILDER.md`](RPU_BUILDER.md). Authoring XML and a playback RPU have different contracts.

| Levels | Decision |
|---|---|
| L0, L1, L3 | Document reference assumptions separately. Preserve measurements, legal written L1 and signed L3 residuals separately. Label any creative mid adjustment. |
| L8, L2 | Use existing preset L8 targets. The current L2 saturation-only approximation cannot reproduce Dolby's CM v2.9 derivation. Report that limitation and test legacy playback separately if required. |
| L5, L6 | Verify 206/208 bars against real frames. Test changing aspect ratios before adding per-shot geometry. Trace the 1000/204 values to their calculation and label reference assumptions. Check MaxFALL against frame averages, never shot averages. |
| L9, L11, L254 | Check actual primaries, content type, reference mode and CM signaling on decoded RPUs. Preserve known correct values. |
| L10 and extended L8 | Defer custom targets, mid contrast, highlight clipping and six-vector color until a demonstrated benefit warrants builder, schema, player and preview changes. Current L8 length 10 omits those controls. |

## CB1 experiments

At CB1 revision 6d32d75, src/cb1_hdr10_temporal.c distinguishes exposure changes from cuts and stops statistics at a future candidate cut. Compare this with the existing histogram detector and seven-shot smoothing on labeled flashes, fades, shot/reverse-shot dialogue and abrupt location changes. Measure false cuts, missed cuts and adjacent trim jumps within the same scene. Use offline future frames, without adding playback latency. Keep the experiment separate from grading so segmentation changes cannot confound the blind test.

Borrow target compatibility checks and saturated-highlight stress tests from CB1 docs/ALGORITHMS.md. Its HDR10-trained residual model and player-side pixel mapping have different inputs and outputs. Neither establishes an HLG grade. Evaluate any learned model only against held-out HLG material with reliable references.

## Independent acceptance checklist

- Reproduce the counts from both manifests. Decode actual output and check all three low-light edge cases, legal ranges, active area, trim targets and unchanged HLG picture payloads.
- Compare native HLG as a separate reference because TV picture modes can change. Blind and randomize measured DV versus L3, winner versus auto, then winner versus Claude. Repeat on the same scenes and a brighter title. Record ties, black detail, skin, saturation, highlight texture and pumping. Keep the simpler version on ties or repeatable regressions.
- Report duration-weighted signed changes and percentiles for effective L1, per-target power and saturation, neutral share and fallback counts. Report simulated mean linear luminance, clipping and shadow changes separately from meter readings and viewer choices. Never translate trim codes directly into a claimed TV brightness gain.
- Run hdr-analyze workspace and CUDA gates, native player fixture and device tests, advisor tests and add-on make check. Exercise rollback. Record exact revisions, model cost and wall time. Require the owner's blinded verdict before enabling a new default.
