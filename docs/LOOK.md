# Generated L3 and trims: the look

Design and evidence for [roadmap](../ROADMAP.md) item WS4. `mkvdovi` writes the default look
below into every generated HDR10 and HDR10+ RPU (`--look`, WS4.3; "In mkvdovi" below), through the
per-shot L3, L8 and L2 of `dovi_rpu_builder` ([RPU_BUILDER](RPU_BUILDER.md)). `mkvdovi` 0.9.0 wrote
measured L1 with neutral L2 and a neutral L3, which `--look off` keeps. The experiment ran outside
the repo on 2026-12-07; its tools and records are in the owner's work directory.

## What a display applies

Two pulse rounds on the LG OLED C9 (Plex on the Shield TV Pro, Dolby Vision Cinema). Each file
alternates one level every 2 s over a fixed pattern.

| Level changed | RPU | Result |
|---|---|---|
| L1 max, avg, min | CM v4.0 | pulse |
| L2 slope at 100, 600, 1000 nits | CM v4.0 (L254, no L8) | steady |
| L2 slope at all three targets | CM v2.9 (no L254) | pulse |
| L8 slope at 100 nits, at 600 nits | CM v4.0 | pulse |
| L8 slope at 1000 nits | CM v4.0 | steady |
| L8 saturation gain, L8 mid contrast | CM v4.0 | pulse |
| L3 average offset | CM v4.0 | pulse |
| L6, L11 | CM v4.0 | steady |

A third round (2026-12-21, WS4.11) played a Profile 8.4 HLG file (`bt2100` composer, CM v4.0)
through Jellyfin on the same Nvidia Shield into the C9, Dolby Vision Cinema, with the Dolby
Vision badge shown. L1 average, L3 average
offset and L8 power (100, 600 and 1000 nits together) pulsed the whole picture's brightness; L8
saturation gain pulsed the colours and left the greys steady; the control stayed steady. So the
C9 reads the L3 average offset, L8 power and L8 saturation in 8.4 RPUs, and L8 power acts, which no
8.1 round tested. Not tested in 8.4: L8 slope and mid contrast, and any single L8 target.

The C9 runs its CM v4.0 mapping when the RPU carries L254 and then reads L8 and L3, not L2.
Without L254 it reads L2. The 2026-11-25 reading "the C9 ignores L2 trims" came from L2 inside
CM v4.0 RPUs. No open renderer applies L3 or a trim, so only a device can show their effect.

## What a retail CM v4.0 title carries

One retail Profile 7 episode with CM v4.0 metadata (424 shots), read with `dovi_tool` and
measured with `hdr_analyzer_mvp` 0.9.0:

- L8 exists for the 100-nit target only and is nearly constant over the episode: power 1816,
  chroma weight and saturation gain 1843, mid contrast 1638, slope between 1972 and 2102
  (median 2038).
- L1 sits on the format's floors: average 1229 on 99% of shots, maximum 2081 on 69%, minimum at
  most 12. L3 carries the difference: average offsets with a median of -306, maximum offsets down
  to -1041, minimum offsets up to +212.
- L1 + L3 against our measurement, per shot: minimum median difference 0 (MAE 29); maximum
  median +50 (MAE 181); average r = 0.967, but as `0.51 × mean + 595`, not the mean. The two
  lines cross at 1214 codes, so the authored average is higher than the mean in dark shots.
- The 100-nit L2 equals L8 in chroma weight, saturation gain and tone detail on every shot. Its
  slope, offset and power differ on every shot. The 1000-nit L2 is neutral within 2 codes.

In 18 retail CM v2.9 cuts (9 titles, 266 shots) the 100-nit L2 is a per-title look. Title means
of the slope run from 1264 to 2201 with a standard deviation of 13 to 91 codes inside a title, and no trim
correlates with L1 above 0.31. A linear model on L1, tested on the titles it had not seen, is
worse than neutral (slope RMS 373 against 345 codes). A shot's statistics do not predict a
colourist's trim.

## The blinded comparison

One HDR10 episode (955 shots, 1000-nit master, measured peaks to 4501 nits). `mkvdovi` 0.9.0
delivers L1 as measured in 28 of its 955 scenes: the generator lowers the minimum in 895, raises
the average in 468 and the maximum in 14. Three scenes (a candle-lit interior, a night exterior
with a diner, desert daylight) were cut from five versions that share one video stream:

| Version | RPU |
|---|---|
| A | `mkvdovi` 0.9.0 output |
| B | A plus L3 = measured L1 minus written L1 |
| C | A plus L3 with the retail-like average (below) |
| D | C plus the look (below) |
| E | C plus a stronger lift (gamma +0.25 in dark scenes) |

The owner, on the C9, in scrambled order: D "provided best results, clearly"; it becomes the
default, with C as the fallback. The order of the other versions was not reported. Before the
test the owner had called the plain conversion of this episode "a bit too dark".

## The default look (`auto`)

For a generated Profile 8.1 CM v4.0 RPU, per shot:

- **L3.** Minimum and maximum offsets are the measured value minus the written one. The
  average offset targets `max(mean, 595 + 0.51 × mean)`. Offsets are limited to -2048..2047.
- **Dark weight.** `w = clamp((30 - APL) / 24, 0, 1)`: 1 at 6 nits and below, 0 at 30 nits and
  above (the taper of P14). APL is the mean linear luminance of the shot's middle frame over the
  active area, as the median of the logarithms over the shot and three neighbours on each side
  (fewer at the ends of the title; an even count takes the mean of the two middle values; at
  least 0.01 nits), so a scene keeps one look across its cuts. `mkvdovi` reads the middle frame's
  value from sidecar v9 (`frames.luminance_nits` at `(start + end) / 2`, in measured frames); the
  experiment read it from a 480x270 downscale of the same frame.
- **L8, 600-nit target (index 27).** Gamma `+0.10 × w`; saturation `+0.04 × w + 0.06 × (1 - w)`.
- **L8, 100-nit target (index 1).** Gamma `+0.10 + 0.08 × w`; saturation `+0.06`.
- **L2.** The saturation gain of the same target's L8; every other field neutral.
- Slope, offset, chroma weight and tone detail stay neutral. Mid contrast and highlight clipping
  are not written.

Controls map to codes as in Dolby's metadata XML: power `2048 + 2048 × (2 / (1 + gamma / 2) - 2)`,
saturation `2048 + 2048 × value`. A gamma lift raises the mid-tones and leaves black and the
highlights in place.

## Decisions (owner, 2026-12-07)

- D is the default for generated HDR10 conversions; C (`l3`) is the fallback; `off` keeps today's
  neutral output.
- The look is a built-in formula. No model runs inside a conversion. A separate advisor lets
  headless Claude Code view a title's contact sheets and write a look file that `mkvdovi` reads
  ("The look advisor" below).
- The average mapping's two constants are fitted on one retail title's shipped metadata.
  `docs/PROVENANCE.md` gets a sentence saying so when the code lands.
- `mkvdovi` keeps a record of each conversion (measured and written L1, L3, the look and its
  inputs), so the constants and the look can be reviewed weekly against real conversions.

## Decisions for WS4.3 (2026-12-08)

Owner:

- The WS4.3 gate's "plan reproduced within 2 codes" is met by three checks. `l3` and `auto` match
  the plan's written L1 and L3 on every shot. `auto`'s L8 and L2 codes are within 2 on at least
  891 of 955 shots, none above 40. `auto` equals a port of the experiment's planner fed the same
  sidecar v9 light on every shot. The rest is the experiment's 480x270 downscale.
- `mkvdovi manifest` and `manifest --rpu` stay at `--look off`; the fork gets the look in a later
  step. Reversed for `mkvdovi manifest` by WS4.8 (below); `manifest --rpu` keeps no look.
- The record is `<output stem>.look.json` beside the output. `MKVDOVI_RECORD_DIR` collects records
  in one folder instead. A failed write only warns.

Agent (recommended; owner may override): the APL is the middle frame's light level, not the
scene mean (64 shots off against 219); the look is CM v4.0 only, so `--cm-version v29` gets none;
near-black shots keep the plan as viewed; an analyzer without light levels gives `l3` with a
warning under the default, and an explicit `--look auto` or look file refuses.

## Decisions for WS4.8 (2026-12-08)

Owner:

- The playback manifest carries the look: `mkvdovi manifest --look`, with the conversion's
  default `auto`. This reverses WS4.3's "the manifest stays at `--look off`".
- Manifests made before the look are not made again; only new jobs (the subtitles add-on's Modal
  worker) get it. A manifest without a look plays as before, with L1 only.
- The player applies a look the manifest carries. A hidden adb setprop turns it off for A/B tests
  (a NuvioTV fork step).
- A sidecar before version 9 is analyzed again only when a run needs the light levels, in a
  conversion and in a manifest.

Agent (routine; owner may override):

- The look is an additive `look` key within manifest version 1, not a version 2. A manifest
  without the key means the look is off; readers that predate it (the APKs that pin
  `dovi_rpu_builder` 0.8.0) ignore it and write L1 only; the add-on's `version == 1` check stays;
  the add-on can ship before the fork.
- The key holds parallel columns, one entry per shot, so every shot of a look carries the same
  blocks; a manifest whose shots differ is refused. mkvdovi's looks always carry the same blocks.
- Unknown keys inside `look` are refused, unlike the rest of version 1.

## In mkvdovi

`--look <auto|l3|off|FILE>` ([CLI reference](CLI_REFERENCE.md)), default `auto`, for an HDR10 or
HDR10+ input whose Profile 8.1 CM v4.0 RPU `mkvdovi` generates from measured shots (the hybrid
pieces for HDR10+). Code: `mkvdovi/src/look/` (the formula, the look file, the record) and
`mkvdovi/src/pipeline/look.rs` (the conversion phase); [MKVDOVI_PIPELINE](MKVDOVI_PIPELINE.md)
"RPU generation".

- `auto` is the look above. `l3` writes the L3 alone (version C). `off` writes the neutral L3 and
  no trims, the RPU 0.9.0 wrote.
- A look file holds the controls of `auto` and replaces them. It is JSON, version 1, and refuses
  unknown fields:

  ```json
  {"version": 1,
   "dark_weight": {"full_at_nits": 6, "none_at_nits": 30},
   "target_100": {"gamma": {"bright": 0.10, "dark": 0.18}, "saturation": {"bright": 0.06, "dark": 0.06}},
   "target_600": {"gamma": {"bright": 0.0, "dark": 0.10}, "saturation": {"bright": 0.06, "dark": 0.04}}}
  ```

  A control is `dark × w + bright × (1 - w)`. The file is usable when `0 <= full_at_nits <
  none_at_nits`, every gamma is above -2 and every control gives a code within 0..4095 at both
  ends. A missing, unreadable or unusable file stops a conversion or a manifest before any work
  (exit 1). The message names the reason and the ways on. L3 is not configurable.
  The resume fingerprint names the file by the first 12 hex digits of its SHA-256.
- `auto` and a look file need the light levels of sidecar v9: older measurements are re-analyzed.
  An analyzer whose `--help` does not name `l1-sidecar-luminance` turns the default into `l3` with
  a warning, and refuses an explicit `auto` or look file before any temp work. More than 8
  distinct L2 targets with `--trim-targets` do the same. Under `--require-measurements` and
  `--measure-only` the analyzer's `--help` is not asked: the sidecar must carry the light levels.
- No look for HLG, Dolby Vision inputs (also under `--mdfix`), L1 from HDR10+ metadata, or under
  `--cm-version v29` and `--legacy-madvr-l1` (an explicit look with either is refused at
  startup).
- `mkvdovi manifest` takes `--look` too. It runs the same phase on the same shots and carries
  their trims in the manifest's `look` ([PLAYBACK_MANIFEST](PLAYBACK_MANIFEST.md) "Look"), so the
  player writes the conversion's RPUs; its record goes beside the manifest. `manifest --rpu` has
  no look.
- `--verify` checks every frame's L3, L8 and L2 against the plan.
- The record of each conversion with a look is `<output stem>.look.json` beside the output, or
  `$MKVDOVI_RECORD_DIR/<output stem>.<8 hex digits>.look.json`. Per shot it holds the measured
  and written L1, the L3, the middle-frame and scene light levels, the median and the dark
  weight, and the L8 and L2 codes; above them its `origin` (`conversion`, or `manifest` for a
  `mkvdovi manifest` run), the look, its controls, the mapping constants and
  counts (L3 offsets at their limit, shots whose rebuilt average lies above their maximum). It
  names no file and no path.

## The look advisor

`scripts/look-advisor/look-advisor.py` suggests a look file for one HDR10 or CM v2.9
Dolby Vision title. It runs outside the binaries and uses the Python standard library only. It
needs `ffmpeg` with the `zscale`, `tonemap`, `drawtext` and `tile` filters, `ffprobe`,
and `claude` on `PATH` (not for `--sheets-only`). For a title with a Dolby Vision record it also
uses `dovi_tool` 2.3.3 or newer, to read the studio's trims.

```
look-advisor.py INPUT.mkv --out LOOK.json [--sidecar FILE] [--sheets-dir DIR]
    [--max-sheets 4] [--model opus] [--effort high] [--timeout 600]
    [--max-budget-usd 2] [--retry-wait 10] [--overwrite]
look-advisor.py INPUT.mkv --sheets-only --sheets-dir DIR
```

- It reads the input and its L1 sidecar, version 9, or version 10 of a light measurement
  (`mkvdovi manifest --light`; name it with `--sidecar`). The sidecar defaults to
  `<input stem>_measurements.bin.l1.json` beside the input, where `mkvdovi` leaves it.
- It renders each shot's middle frame into labelled contact sheets, grouped into dark, mid and
  bright by the dark weight `w` that `mkvdovi` computes. `--max-sheets` caps the sheets per group.
- Each dark sheet gets a lifted twin, `dark-N-lifted.png`: the same tiles, with light below 30
  nits shown five times brighter. `sheets.tsv` names it in its `lifted_sheet` column.
- The prompt lists the measured minimum, average and peak of each shot on the sheets, in nits
  (WS4.30). For each group it also gives the median, lowest and highest over all shots, shown or not.
  - The values are the sidecar's `min_pq_12bit`, `avg_max_rgb_pq_12bit` and `max_pq_12bit`. The
    average is a mean of PQ codes turned into nits, so it is not the shot's mean light.
  - For a light measurement the prompt adds that a peak between the measured pictures can be missing.
  - `sheets.tsv` holds the values in its columns `min_nits`, `pq_average_nits` and `peak_nits`.
- The prompt asks for the title's own look. It shows `auto` as one dark, vivid episode's look,
  not as a starting point.
- A title with a Dolby Vision configuration record (ffprobe's `DOVI configuration record`) gets
  another opening (WS4.25). The script checks for the record only, not for the CM version.
  - The prompt says the player keeps the studio's light levels and adds the look's 100-nit values
    to the 100-nit trims it keeps. Those are saturation and chroma weight only: by default the player
    drops the studio's lift, gain and gamma. The 600-nit trims are the look's alone.
  - It also says the sheets show the picture before any trim, and that `auto` can be too strong here.
- For such a title the prompt also shows the studio's L2 trims at 100 and 600 nits (WS4.30).
  - Each shot on the sheets gets the trims of its middle picture: lift, gain, gamma, saturation and
    chroma weight. The summary per group covers the 100-nit trims, without the chroma weight.
  - The prompt calls them evidence of what the studio wanted, and asks Claude not to copy their size.
  - The script reads them with `dovi_tool extract-rpu` and `dovi_tool export --levels`, also under
    `--sheets-only`. The title must have one RPU for each picture the sidecar counts.
  - `sheets.tsv` holds them in its last columns, `studio_100_lift` to `studio_600_chroma_weight`. A
    `-` means the studio set none there. Without trims to show there are no `studio_` columns.
  - Trims that cannot be read do not stop the run. stderr, the prompt and the note say so, and only
    stderr and the note give the reason.
- It takes one answer from a headless `claude -p` call (default: the `opus` alias at effort
  `high`; the alias meant Opus 5.6 on 2026-12-21). `--timeout` (600 s) and `--max-budget-usd` (USD 2)
  apply to each call. A call may only read the sheets and answers the controls of a version 1 look
  file as JSON, with a reason for each.
- A run repeats a call at most twice after a timeout or a `claude` error, each time after
  `--retry-wait` (10 s). It asks once more after an answer the check refuses, with the refusal in
  the prompt. A run therefore makes at most four calls. A call that ran out of its budget is not
  repeated.
- Ctrl-C ends the running `claude` call too.
- The script checks the answer against `scripts/look-advisor/bounds.json` and writes its controls
  as the look file. Beside it goes `<out stem>.advice.json`: the model, the effort, the sheet
  count, `lifted_sheets`, `studio_grade` (whether the title carries a Dolby Vision record),
  `studio_trims` (below), the reasons, `failed_calls` (each with its `result`, `failed` or
  `refused`, `cost_usd` and `usage`), and the look's name in the record (`file:` and 12 hex digits of the file's SHA-256). Its `cost_usd`
  is the sum of every call, failed ones included, or null when one is missing. `usage` holds,
  per model a call billed (Claude Code can bill a small model beside the one asked for), the
  call's `input_tokens`, `output_tokens`,
  `cache_read_input_tokens`, `cache_creation_input_tokens`, `thinking_tokens` and `cost_usd`,
  from the `modelUsage` of `claude -p`'s JSON result, summed over every call, or null when a call
  reported none.
- The note's `studio_trims` is `shown`, `none` (no trim at 100 or 600 nits), `unreadable: <reason>`,
  or null for a title without a Dolby Vision record.
- Neither file, the prompt nor the sheets name a file, title or path.
- Exit status 0: the file is written. Exit 1: a sheet, a Claude call or an answer failed, or
  `claude` is not on `PATH`, and no file is written. The message says what the calls so far cost,
  since no note is written ("spent USD 0.0712 on 2 calls, 1 of unknown cost"). A failed write
  exits 1 too and also says the spend. Exit 2: refused before any work (arguments, input, sidecar,
  `ffmpeg` or `ffprobe`).
- A run that fails once it has asked `claude` keeps the sheets and each call's raw output
  (`call-<n>.json`). The message names the folder: `--sheets-dir`, or a new
  `<out stem>.failed-*` beside `--out` (in the system's temp folder when that one cannot be
  written).
- The script keeps copies of `mkvdovi`'s sidecar version, look file version, `APL_FLOOR_NITS` and
  `WEIGHT_NEIGHBOURS`. `mkvdovi/src/look/advisor_tests.rs` fails when they drift, and checks that
  the `auto` in `bounds.json` equals the built-in look.

### Analysis, advisor and conversion in one command

`scripts/look-advisor/convert-with-look.py` runs three steps, each only when the one before it
succeeded: `mkvdovi --measure-only`, the advisor, and `mkvdovi --look FILE`. It needs `mkvdovi`
with its tools and what the advisor needs.

```
convert-with-look.py INPUT.mkv [--out LOOK.json] [--model opus] [--effort high] [--overwrite]
    [--mkvdovi PATH] [-- MKVDOVI FLAGS]
```

- The flags after `--` go to both `mkvdovi` runs, for example `-- --keep-source --verify`. A
  successful conversion deletes the source unless `--keep-source` is among them.
- The look file defaults to `<input stem>.advised.json` beside the input.
- When the advisor fails, the script asks on a terminal: try again, convert with `--look auto`, or
  stop. Without a terminal it stops. The measurements stay, so a new run starts at the look.
- It refuses before any work what would waste a paid look:
  - `--look`, `--measure-only` or `--hdr10plus-l1` after `--`: the script sets the first two and
    asks for `--hdr10plus-l1 hybrid`, so an HDR10+ title that would lose its look stops instead;
  - `--mdfix`, which gets no look, and any word after `--` that is no flag or flag value;
  - an `--out` that is the title, its output, its look record or its measurements;
  - an existing look file or note without `--overwrite`;
  - an existing `<input stem>.DV.mkv`. With a `mkvdovi_temp_<input stem>` folder beside it, the
    message says the output may be unfinished.
- With several measurements of the title beside it, the run stops after the analysis, before the
  advisor is asked: keep the ones the conversion uses.
- The analysis runs with `--look auto`, so `mkvdovi` refuses flags that allow no look, such as
  `--cm-version v29`, before the advisor is asked.
- When the conversion fails, the message gives the command that runs it again with the same look.
- Exit status 0: converted. 1: stopped after the advisor failed, or by
  several measurements. 2: refused before any work. 130:
  interrupted. Otherwise it is the status of the `mkvdovi` run that failed.

### Decisions for WS4.4 (owner, 2026-12-08)

- Each gamma stays within `auto` ± 0.12 and each saturation within `auto` ± 0.08. Replaced by
  the safety net of 2026-12-10 (WS4.15).
- `full_at_nits` lies within 2..15 and `none_at_nits` within 15..60, with `full_at_nits` below
  `none_at_nits`. Replaced by the same safety net; `full_at_nits` stays below `none_at_nits`.
- An answer outside the bounds is refused, not clamped.
- One `claude` call per run, with no retry. The retries of WS4.10
  replaced "no retry"; WS4.15 asked for three answers until 2026-12-21.

### Models and effort levels (2026-12-10)

The Opus rows were measured on Opus 5.5. Opus 5.6 has not been run through this comparison.

The advisor's own prompt, sheets and checks on the A/B title (288 of 955 shots on 12 sheets),
asked twice per row. No look file was written and no RPU changed.

| Model, effort | Cost per run | Time | Controls moved from `auto` | Largest move |
|---|---|---|---|---|
| Opus low | USD 0.20 | 17 s | 2, 0 | 41 codes |
| Opus medium | 0.22 | 24 s | 4, 2 | 62 |
| Opus high | 0.21 | 28 s | 3, 0 | 41 |
| Opus xhigh | 0.65 | 190 s | 0, 2 | 37 |
| Fable low | 0.42 | 20 s | 5, 3 | 41 |
| Fable medium | 0.36 | 20 s | 5, 4 | 51 |
| Fable high | 0.61 | 33 s | 1, 2 | 37 |
| Fable xhigh | 0.88 | 104 s | 3, 2 | 55 |

- All 16 answers passed the check, and every run read all 12 sheets.
- Every answer stays near `auto`: no control moves by more than 62 trim codes, where `auto`'s own
  dark lift is 338 codes at 100 nits and 195 at 600. Three Opus answers equal `auto`.
- Two runs of one model and effort differ by 37 to 62 codes (median 41). Two runs of different
  rows differ by at most 62 (median 41). On this title the test shows no effect of the model or
  the effort on the numbers.
- Leanings, within that noise: Fable raised the dark gamma in 6 of 8 runs (to 0.20 or 0.21 at 100
  nits), Opus in 3 of 8. Three runs moved the dark weight's knees (to 6 and 40, or 8 and 24).
- The title is the one `auto` was made on, and the prompt says to start from `auto`, so "keep
  `auto`" is the expected answer. A title that needs another look is the test that can rank the
  models (WS4.5).
- The default stayed Opus at `low` until 2026-12-21.

### Decision of 2026-12-21 (owner)

- One answer per look instead of the median of three, at effort `high` instead of `low`, on
  Opus 5.6.
- The evidence at hand does not favour the median: two runs of three answers lay 19 to 69 codes
  apart (WS4.15), two single answers 37 to 62 (the table above). The two tests used different
  prompts and titles, so they are no direct comparison.
- In that table an Opus run at `high` cost USD 0.21 against 0.20 at `low`, and took 11 s longer.

## Decisions for WS4.10 to WS4.14 (2026-12-10)

Owner:

- A failed look step is never silent: the user is told what failed and can fix it before the
  conversion goes on. This reverses "an unusable file warns and uses `auto`" (WS4.4).
- HLG gets the look workflow (WS4.11 to WS4.14).
- CM v2.9 Dolby Vision titles get the look in the player; the colorist's L1 stays and L3 adds
  only the look's mid-tone lift (2026-12-09, WS4.9).

Agent (routine; owner may override), built in WS4.10:

- `mkvdovi --look FILE` and `mkvdovi manifest --look FILE` refuse a missing, unreadable or
  unusable file before any temp work. The message names the reason and the ways on: fix the file,
  run the advisor again, or pass `--look auto`. A conversion deletes its source, so a look that
  fell back cannot be made again from the output.
- The advisor asks again after a timeout or a `claude` error, at most twice, and once more after
  an answer the check refuses, with the refusal in the prompt. This replaces "no retry". After the
  last failure it keeps the sheets and the raw answers in a folder it names.
- The retries count per run, and a call that ran out of its budget is not repeated (2026-12-21).
  With one answer per look a run makes at most four calls.
- One command beside the advisor runs the analysis, the advisor and the conversion. When the
  advisor fails it asks on a terminal: try again, convert with `auto`, or stop. Without a
  terminal it stops.

Agent, the order for HLG:

- First a pulse test (WS4.11). Result 2026-12-21: the C9 applies L3, L8 power and L8 saturation
  in a Profile 8.4 RPU ("What a display applies").
- Then the light level (WS4.12): sidecar v9 records it for PQ input only.
- Then `--look` for generated 8.4 RPUs, off by default (WS4.13). The average mapping and the
  look's sizes come from PQ titles, so a blinded A/B on an HLG title decides the default.
- Last the advisor (WS4.14), which refuses an HLG sidecar today.

## Decisions for WS4.15 to WS4.18 (2026-12-10)

The sizes of `auto` are one colourist's choices from one title's contact sheets. Every other
film or series gets the same sizes; only the L3 and each shot's dark weight follow the title.
WS4.15 is built and its gate is open; WS4.16 to WS4.18 are not built.

Owner:

- The look advisor works as the colourist of each title. `auto` is one title's look, not the
  reference every other look starts from.
- The advisor's limits become a safety net: each gamma from -0.15 to +0.40 and each saturation
  from -0.15 to +0.25, on both targets; `full_at_nits` from 1 to 20 and `none_at_nits` from 10
  to 100. This replaces `auto` ± 0.12 and ± 0.08 (WS4.4).
- Four tuning steps go on the roadmap: the median of several answers, a viewing test of an
  advised look against `auto`, a readable view of the dark sheets, and the owner's verdicts in
  the prompt.
- A look per sequence of shots goes on the roadmap too, built only after the viewing test.

Agent (routine; owner may override), the plan per step:

- **WS4.15, the colourist's brief.** The prompt asks for this title's own look and shows `auto`
  as the look that won on one dark, vivid episode. `bounds.json` takes the limits above; every
  corner with `full_at_nits` below `none_at_nits` stays a look file `mkvdovi` reads, and
  `mkvdovi/src/look/advisor_tests.rs` changes with it. The dark sheets get a second rendering
  with the shadows lifted, labelled as such: today a dark tile is almost black, so the model
  cannot tell a face in shadow from no face. The script asks three times and writes each
  control's median, with the spread in `<out stem>.advice.json` (one answer since 2026-12-21).
  Gate: on three unlike titles,
  the trims of each title's own shots differ more between titles than two runs of one title.
  The model test above is the baseline: single answers 37 to 62 codes apart. Result (2026-12-10,
  `docs/ROADMAP_LOG.md`): not met; runs of one title lie 19 to 69 codes apart, title pairs
  from 20.
- **WS4.16, the viewing test.** One HDR10 title unlike the first, bright or muted, which the
  owner supplies. Three scenes in three versions that share one video stream: `--look off`,
  `auto` and the advised look, in scrambled order. It widens WS4's own gate (`auto` on a second
  title). The verdict decides whether the one command of WS4.10 becomes the documented way to
  convert HDR10, and whether WS4.18 starts.
- **WS4.17, the verdicts.** A small file beside the advisor holds each viewing test: the kind of
  title, the versions' controls, which one won and the owner's words. The prompt quotes it. A
  missing file changes nothing, and it names no file or path.
- **WS4.18, a look per sequence.** Look file version 2 adds a list of shot ranges, each with
  version 1's controls; shots outside every range take the title's look. `mkvdovi` reads both
  versions. Controls blend across a range boundary inside one scene, so a cut does not jump.
  It changes `mkvdovi/src/look/`, the record and `--verify`; the manifest already carries
  per-shot trims.
- **WS4.5** now also reviews the advised looks: when the looks the owner approved agree on a
  control, `auto` is refit from them.

## Limits and open questions

- One title, one viewer, one display, three scenes. WS4.16 adds a title.
- `auto`'s sizes come from that one title (WS4.15 to WS4.18 are the remedy).
- Nothing previews L8 before a device plays it; the sizes above were chosen from contact sheets.
- The APL in code is the middle frame's light level from sidecar v9 (PQ only), not the scene mean.
  On the A/B title `mkvdovi --look auto` reproduces the viewed plan's L1 and L3 on all 955 shots,
  and its L8 and L2 within 2 codes on 891 (64 shots differ, by up to 40 codes, because the
  experiment measured a 480x270 downscale); it equals the experiment's planner fed the same light
  levels on every shot (WS4.3 gate, 2026-12-08). `--look l3` reproduces version C on all 955. Four
  near-black shots keep an L1 + L3 average above their maximum, as viewed; the record counts them.
- The fit rests on a dark title with two shots above 1400 codes; above the crossing the mean is
  kept. HDR10+ hybrid input takes the same rule. HLG (Profile 8.4) has no look yet (WS4.12 to
  WS4.14).
- Two advisor runs on one title differed by 19 to 69 trim codes, and two titles by as little as
  20 (WS4.15 gate run: three answers per run, Opus 5.5 at `low`). One answer from Opus 5.6 at
  `high` is not measured. No viewing test has compared an advised look with `auto`.
- A CM v2.9 display reads only L2 and so gets the saturation, not the gamma lift. Dolby's own
  L8-to-L2 conversion of the luminance trims is not public.
- The C9 ignored the 1000-nit L8, so no 1000-nit trim is written.
