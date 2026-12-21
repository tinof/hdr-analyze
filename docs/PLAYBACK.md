# Playback tests on the owner's devices

Written 2026-10-17 (ROADMAP WS6 (2)) from how the P8 test (2026-10-11 to 2026-10-13) and the WS6
and P10 viewings (2026-10-17) were run, and what they did not record.

A playback test answers one question that open-source decoders cannot answer, such as "does the
TV apply the composer in the RPU?" (P8) or "does the TV read codes as `code / 1023` or
`code / 1024`?" (WS6). It is the gate for P8, for the WS6 normalization question and for the P10 `ms_weight` step.
Claude prepares the files and the guide. The owner views them and reports. Claude logs the
result.

## Devices and paths

- Display: LG OLED C9. It is the only Dolby Vision display available (owner, 2026-10-17).
- Paths used so far: Plex on the Nvidia Shield TV Pro (HDMI into the C9; P8, WS6, P10, WS4 pulse
  rounds) and the Plex app on the C9 (P8). Since 2026-12-21 the path is the Jellyfin app on the
  Shield, served from the Oracle host (owner): results from the Plex path are another path.
  Picture modes used: Dolby Vision Cinema Home (WS6 canaries, P10), Dolby Vision Cinema (WS6.4
  ladder; fixed for the WS6.9 probe, owner 2026-10-27).
- Meter: the owner's X-Rite i1Display Pro, read from this PC (see "Metered tests").
- Record these for every test: player app and version, device software version, TV firmware
  version (C9: Settings > All Settings > General > About This TV), TV picture mode, HDMI path
  (input number, AVR or soundbar in between, eARC) and room light. Since 2026-10-29 the owner's
  default is "same devices as all previous tests" (the Shield into the C9, Dolby Vision Cinema;
  Plex until 2026-12-20, Jellyfin since): Claude logs that and asks again only for the Dolby
  Vision badge per file; versions, HDMI input and room light stay "not recorded" unless the owner
  reports a change.
- **By eye first.** The owner reads tests by eye through the Shield; a test that needs
  the meter goes on the roadmap's "Metered tests (later)" list (owner, 2026-10-29).
- Play every file of a test through the same path. A second path is a separate result.

## Building the files

- **One question per test, decided before viewing.** The guide states what each outcome means
  before the owner views anything. A pre-registered table maps each observation to a decision.
- **Matched material.** All files in a group share one HLG or PQ base layer, byte for byte
  (`dovi_tool remove` plus `cmp`). Only the RPU differs. The decoded frames are checked against
  the source: `ffmpeg -f framemd5` on every frame for synthetic patterns. A synthetic pattern
  that depends on exact codes is encoded losslessly (x265 `lossless=1`). The level is set with
  `hevc_metadata=level=5.1`, because x265 writes level 8.5 for lossless streams, and a hardware
  decoder may refuse that. Such a stream played without problems through Plex on the Shield
  (WS6, 2026-10-17).
- **Produced like mkvdovi.** Files come from `mkvdovi --verify --keep-source --no-resume` on a
  copy. A diagnostic RPU (canary) is written from that RPU with a recorded tool. It is injected
  with `dovi_tool inject-rpu` and muxed with `mkvmerge`. Checks: every frame of the RPU
  extracted from the muxed file carries the intended composer, the extracted RPU equals the
  written one byte for byte, and a field diff against the control shows only the intended
  fields changed.
- **A canary first.** A test that depends on the device applying the RPU includes a file whose
  RPU makes the picture obviously wrong if it is applied, for example the green canary of P8.
- **Do not assume the device's neutral is the model's.** The device's arithmetic is not the
  model's. (WS6.9, 2026-10-29: the shift below appears near BL chroma code 944, where it grows with
  the gain. At 912 and 160 there was no large shift: grey within about ±2 codes at gain 10, where
  the WS6.4 law predicts +12; at 912 the WS6.6 canary also found no gain dependence at sub-code
  level, gain 5 agreeing with gain 10.) In WS6 a steep chroma composer (coefficients 3.73 on u, u², u³, constant about −9.3)
  came out the same uniform green on every patch, where the model predicted a green-to-magenta
  row. The slope ladder (WS6.4, 2026-10-21) showed why: the C9 follows the curve's shape at every
  slope up to 20.46, but the apparent neutral moves to higher BL chroma codes as the gain grows
  (about +2.5 codes at gain 2.5, +5 to +6.5 at gain 5, more than +12 at gain 10), which is
  consistent with the uniform green. A test whose verdict depends on where grey sits must
  measure or cancel that shift first (WS6.8/WS6.9), or span it with its patches. Scale the patch
  spacing with the steepness: the WS6.3 ladder uses rows 1, 2 and 4 codes apart, because at 4
  codes the steep rungs pushed even the middle patches past what the display can show (600
  nits, P3).
- **Fractional codes.** A patch at code c + 0.5 is a checkerboard of c and c + 1 on the chroma
  samples (c + 0.25: one sample in four at c + 1); libplacebo renders it as the mean (WS6.9 probe,
  within 0.05 code). The owner did not report seeing a 1-code dither; a 2-code checkerboard (911
  and 913) was picked against a flat 912 on 2 of 6 pages of the WS6.6 texture catch, so put the same
  kind of dither on both sides of a compared pair. "Find the greyest" rows of 4-, 1- and half-code
  steps reached only about ±2 codes unhinted (WS6.9 pass 1); the forced choice below gave the
  decisive reading.
- **End answers are bounds.** When the greyest patch of a row is its first or last, grey lies at or
  beyond that end; the reading uses a finer row or rebuilds the file centred on the coarse answer
  (a second pass), never the end patch's code.
- **A row for every observation.** The interpretation table includes "all patches look the same"
  and "nothing looks as predicted", so a result outside the hypotheses is still logged as an
  outcome, not argued into one.
- **Control.** One file in the group is the normal mkvdovi output for the same base layer.
- **No plain HLG file as a reference through Plex.** In P8, Plex played a plain HLG file as SDR,
  so a plain HLG file only goes in when the player path is known to signal HLG.
- **Pulse files** (WS6.10, 2026-11-25). A test of whether a level is applied alternates that one
  level every 2 s over one still pattern, and every file, the control included, sets scene
  refresh on the same frames. Its reference render uses `peak_detect=0` and the spline curve
  with an SDR target, since clip tone mapping cannot respond to L1. ffmpeg n9.0.2's
  vf_libplacebo is v7.374.0, not the 7.387.0 that `scripts/build-libplacebo.sh` pins for the
  curves. Result (WS6.11, 2026-11-25, C9 through Shield Plex, DV Cinema): L1 max, avg and min
  pulsed; L2 trims, L6 and L11 stayed steady, which means no per-scene response, not that the TV
  never reads them. The control was not reported. Those L2 trims sat in CM v4.0 RPUs. Round 2
  (2026-12-07, same chain) pulsed L8 slope at 100 and 600 nits, L8 saturation and mid contrast,
  L3, and L2 in a CM v2.9 RPU; L8 slope at 1000 nits stayed steady. A pulse result holds
  only for the CM version of its RPU, so a guide names it: on the C9, L8 acts with L254 and L2
  without it. Round 3 (WS4.11, 2026-12-21, Jellyfin on the Nvidia Shield, DV Cinema) played a
  Profile 8.4 HLG file with the `bt2100` composer in a CM v4.0 RPU (Dolby Vision badge shown): L1
  average, L3, L8 power and L8 saturation pulsed, the control stayed steady. L8 pulsed the 100,
  600 and 1000-nit targets together, so the round says nothing about a single target.
- **Reference renders.** libplacebo with pinned settings: `apply_dolbyvision=1`,
  `upscaler=bilinear`, clip tone mapping and clip gamut mapping for numeric checks. The libplacebo
  version goes into `versions.txt`. With its default chroma upscaler, vf_libplacebo v7.374.0
  moved the WS6 canary by about half a code. Gate the numeric check on patches inside the
  display range. On saturated patches with a channel near black, v7.374.0 departs from the
  model by up to 53 codes (WS6.3, 2026-10-18), so check only their hue order. Renders are SDR
  approximations: they show hue, not the TV's brightness. In P8 the preset's grey tint was
  predicted lavender and seen yellow.

## Naming and hand-off

- Jellyfin on the Oracle host (owner, 2026-12-21). Files go to `/srv/data/hdr-tests/<ID>-<name>/`,
  which the "HDR Tests" library scans. That library is home videos with internet metadata,
  real-time monitoring, trickplay, chapter images, LUFS and local metadata off.
- Each test is a Jellyfin collection named after its step (for example "WS4.11 HLG Dolby Vision
  pulse"). Name the files so that their sort order is the play order (`01 Page 1`, `02 Page 2`,
  ..., the control last), and set the collection's display order to sort name: Jellyfin
  otherwise lists by date. Check the order `GET /Users/<id>/Items?ParentId=<collection>` returns.
  The owner reports by item title.
- Write `VIEWING_GUIDE.txt` from [`VIEWING_GUIDE.template.txt`](VIEWING_GUIDE.template.txt) into
  the work directory. Sections 0 to 3 go into the collection's overview (a locked field), so the
  owner reads them on the TV; section 4, the key, stays in the work directory.
- Before hand-off, Jellyfin's `VideoRangeType` must read `DOVIWithHLG` for every 8.4 file and
  `DOVIWithHDR10` for every 8.1 file (`DOVIWithHDR10Plus` when the source carried HDR10+,
  which the copied base layer keeps); any other value refuses the file. The server never
  transcodes video, so a file the Nvidia Shield cannot direct-play fails instead of playing.
- `cmp` every file after copying. Real-time monitoring is off, so scan the library with
  `POST /Items/<library id>/Refresh?metadataRefreshMode=Default&imageRefreshMode=Default`: without
  the refresh modes Jellyfin adds new files without probing them. The call only queues the scan,
  so poll `GET /Users/<id>/Items?ParentId=<library id>&Recursive=true&Fields=MediaStreams` until
  every copied file is listed with its video stream. Then run the range check above and add the
  collection (`POST /Collections`). The admin credentials are in `~/.config/jellyfin/admin.txt`
  on the host.
- Delete a finished test's folder and collection only when the owner asks.
- Work files, logs, `versions.txt` and a `run.sh` that rebuilds the set go to
  `~/mkvdovi-work/<test>-<date>/`, never into the repository.

## Blinding

- File names carry no answer: titles such as `Page 1`, `Page 2`, ... in an order that does not
  follow the hypothesis. The control may be named, because it is not compared for preference.
- The guide has the questions and the report form first. The key, the interpretation table and
  the reference renders stay in the work directory for every test; Claude reveals them only after
  the owner's report ("Naming and hand-off").
- The guide never says where the answer is expected ("grey should sit near the middle"): the
  WS6.9 pass-2 guide did, and its answers then repeated the same patch positions across gains
  and arms, although a code was a 4× larger colour step at the high gain. Answers that do not
  move with the colour step follow the position; such a pass carries no sub-code reading.
- **Forced choice beats "find the greyest".** Two touching patches, "which is greyer?", with the
  decisive pair repeated on balanced sides, mirrored pages, a gain-0 page, a catch pair of
  identical means (one flat, one dithered), and opposite-sign gains so a preference for one tint
  shows as a disagreement (WS6.5 design, 2026-10-29).

## What the owner reports

- The section 0 fields of the guide (player, device software, TV firmware, picture mode, HDMI
  path, room light).
- For each file: the Dolby Vision badge or DV picture mode (yes or no), and the answer to the
  test's question, in the guide's words (for example "grey = patch 3").
- How sure the owner is, and anything unexpected, in the owner's own words.

When the owner reports in a session, Claude asks the questions with the question tool: the
setup fields first, then one question per file. Every file of a group gets the same answer
options, in the same order, and no option or description hints at the expected answer. An
answer outside the options goes in as typed. If the answers fit no row of the table, Claude asks
what the picture looks like (for example uniform or graded across the patches) before drawing a
conclusion. The interpretation and any blinding key are shown only after all answers are in.

## Metered tests

Written 2026-10-27 from the WS6.8 build (neutral-finder probe). A test whose answer is a
position (where grey sits, to a fraction of a code) is read with the owner's X-Rite i1Display
Pro rather than by eye.

- **Meter path.** ArgyllCMS 3.5.0 `spotread.exe` on the Windows side (installed 2026-10-27 next
  to DisplayCAL's 2.3.1, under `%APPDATA%\DisplayCAL\dl\Argyll_V3.5.0`), called from WSL with
  `-O` (one reading per call) and the WOLED spectral correction
  `LG OLED 6-Series (i1 Pro 2, ColorMunki Photo).ccss`. Use 3.0.0 or later: 2.3.1 lacks the i1d3
  Rev B low-light fix for OLED. 3.2.0 and later also accept piped stdin on Windows, which a
  persistent `spotread` session (faster than one call per reading) would need.
- **Time the meter first.** The guide's first step takes a few readings and reports the
  cadence. Holds are sized from it (at least 2 whole readings inside each hold, 1 s clear of
  its edges).
- **Not blinded.** The meter reads the files, so they are named by role. The canary is a file
  whose composer ignores the BL chroma: it must read the same at every code.
- **Segment by the timeline, not by luminance.** Steep composers move a patch's luminance far
  from its neighbours (in the libplacebo render of the WS6.8 gain-10 file the brightest hold
  reached about 17× the neutral hold, 2019 against 117 cd/m², and over 5× the MARK). A
  bright MARK before any test content anchors the timeline; a second MARK and dim gaps check it.
- **Ratios, not absolute colour.** The analysis compares ln(R/G) and ln(B/G) against a gain-0
  reference played at the start, middle and end; ratios do not move with the C9's
  static-image dimming, and the reference is interpolated in time for white-point drift.
- **Shuffle and scramble.** Holds play in a fixed shuffled order inside each file and the files
  in a scrambled order, so drift does not line up with the code or the gain.
- **Self-test before hand-off.** The analysis runs on synthetic devices with known answers
  (each hypothesis, drift, curvature, noise, an output offset) and on libplacebo renders of the
  delivered files; every case must give its pre-set outcome, and none may give a false answer.

## How results are logged

- `docs/ROADMAP_LOG.md`: a dated entry with what was viewed, the build (mkvdovi version and
  commit), the section 0 fields, the owner's words per file quoted as reported, the outcome
  from the pre-registered table, what the test does not cover, and the local work directory.
- `ROADMAP.md`: the item's status, the Log row, and the gate it closes or leaves open.
- The test's Jellyfin collection: its overview starts with "Done <date>:" and the one-line result.
- Claude's project memory: the test's note (files, result, what is still open).
- A missing section 0 field is written as "not recorded", never guessed.
