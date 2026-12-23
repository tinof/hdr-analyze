# Live manifest (P15.6)

Status, 2026-12-22: the format, its parser and writer, and the matcher are implemented in
`dovi_rpu_builder::manifest`. [`mkvdovi manifest --live-dir`](#mkvdovi-manifest---live-dir) writes
live manifests (P15.8). No program reads them yet; the NuvioTV fork (its step DV4.20) is the first
planned reader.

## Purpose

The [playback manifest](PLAYBACK_MANIFEST.md) carries measured per-shot Dolby Vision L1 to a
player. It exists only when the analysis of the whole file has ended. A live manifest carries the
same content in parts, so a player can start while the analysis still runs.

A producer writes one header, then numbered chunks. A reader appends the chunks to one growing
table and checks each access unit (AU) of the stream against it.

Version 1 of the playback manifest does not change. A producer still writes it at the end, and
later playbacks use it. A complete live manifest has the same content, with two exceptions: the
light levels that the header calls provisional, and the L1 sidecar's version and digest.

## Header

One JSON object. "As v1" means the shape and the rules of the playback manifest.

| Key | Value |
|---|---|
| `format`, `version` | `"hdr-analyze.live-manifest"`, 1 |
| `producer` | `mkvdovi_version`, `analyzer_version`, `au_table_version`, `rpu_builder_version` |
| `source`, `track`, `analysis`, `rpu` | as v1 |
| `leading_skipped` | as v1; checked against the picture count when the last chunk arrives |
| `l1_policy` | `"measured"`, the only value |
| `class` | `"full"` or `"approximate"`: the quality class of every covered picture |
| `look` | `{"name": ...}`, or no key when there is no look |
| `provisional` | sorted array, possibly empty, of `rpu.level6` field names |

- `producer` has no digests. The measurement files they would name are not finished yet. Its
  version strings are free text. A program other than mkvdovi writes its own name and version into
  `mkvdovi_version`, here and in its finished manifest.
- With a `look` every chunk carries trims, and without one no chunk does. A look needs a CM v4.0
  `rpu`, as v1. It goes with both classes.
- `provisional` names the light levels that the finished manifest may change:
  `max_content_light_level` and `max_frame_average_light_level`. A producer lists them when the
  source states no MaxCLL or MaxFALL, because the measured values exist only at the end.

A header, with whitespace added and the digests shortened:

```json
{"format": "hdr-analyze.live-manifest", "version": 1,
 "producer": {"mkvdovi_version": "0.10.1", "analyzer_version": "0.10.1+cuda",
              "au_table_version": 1, "rpu_builder_version": "0.10.1"},
 "source": {"file_name": "title.mkv", "size_bytes": 3758096384, "head_sha256": "a1a1…",
            "tail_sha256": "b2b2…", "lookup_key": "c3c3…"},
 "track": {"container": "matroska", "codec": "hevc", "width": 3840, "height": 2160,
           "codec_private_sha256": "d4d4…", "time_base": [1, 1000]},
 "leading_skipped": 0,
 "analysis": {"luminance_mapping": "pq", "downscale": 1, "sample_rate": 1},
 "rpu": {"profile": "8.1", "composer": null, "source_range": [7, 3079],
         "cm": {"version": "V40", "source_primary_index": 2, "content_type": 1,
                "reference_mode": false, "trim_targets_nits": [100, 600, 1000]},
         "level6": {"max_display_mastering_luminance": 1000, "min_display_mastering_luminance": 50,
                    "max_content_light_level": 1000, "max_frame_average_light_level": 400},
         "level5": null, "l1_avg_pq_cm_version": "V29"},
 "l1_policy": "measured", "class": "full", "look": {"name": "auto"},
 "provisional": ["max_content_light_level", "max_frame_average_light_level"]}
```

## Chunk

One JSON object per chunk. Decode and presentation indices are absolute, so they count from the
start of the title.

| Key | Value |
|---|---|
| `format`, `version` | `"hdr-analyze.live-chunk"`, 1 |
| `lookup_key` | the header's `source.lookup_key` |
| `index` | 0, 1, 2, ... |
| `aus` | `start`, then `count`, `pts_first`, `pts_delta`, `size`, `non_picture`, `irap_crc32` as v1 |
| `shots` | the columns `start`, `min`, `avg`, `max` as v1, at least one shot |
| `covered_to` | the picture index one past the last shot of this chunk |
| `look` | the columns `l3`, `l8`, `l2` of v1's `look.shots`, one entry per shot of this chunk |
| `last` | `true` only on the last chunk |

- `aus.start` is the decode index of the chunk's first row: the number of AUs in the chunks before
  it. `count` may be 0. Then `pts_first` is null and the columns are empty. This happens when all
  pictures of the last shots were in an earlier chunk.
- The first shot starts at the `covered_to` of the chunk before, and at 0 in chunk 0. Shots and
  covered pictures therefore have no gap and no overlap.
- Every chunk of a look has the same blocks: the L3, L8 targets and L2 targets of chunk 0.
- On the last chunk `covered_to` is the picture count. Nothing follows it, and with it the reader
  is complete. There is no separate end message.

The first of two chunks of a nine-picture title. AU 1 is a picture that is not covered yet:

```json
{"format": "hdr-analyze.live-chunk", "version": 1, "lookup_key": "c3c3…", "index": 0,
 "aus": {"start": 0, "count": 5, "pts_first": 0, "pts_delta": [167, -84, -41, 83],
         "size": [184213, 60122, 21874, 9120, 8844], "non_picture": [],
         "irap_crc32": [[0, 2774811493]]},
 "shots": {"start": [0, 2], "min": [0, 0], "avg": [709, 912], "max": [2851, 2851]},
 "covered_to": 4,
 "look": {"l3": {"min": [0, 0], "avg": [138, 138], "max": [-1300, -1300]},
          "l8": [{"target_display_index": 1, "slope": [2048, 2048], "offset": [2048, 2048],
                  "power": [1853, 1901], "chroma_weight": [2048, 2048],
                  "saturation_gain": [2048, 2048], "ms_weight": [2048, 2048]}],
          "l2": []},
 "last": false}
```

Both documents refuse unknown keys at every depth. Only `analysis` takes any key, because it is
free-form provenance. Version 1 of the playback manifest ignores unknown keys outside `look` for the
sake of old readers. This format has no old readers.

## Chunk rule

A picture's presentation index is the rank of its pts among the pictures. With B-frames a picture
can decode after pictures that come later on screen. If such a picture arrived in a later chunk, it
would move the index of pictures that are already in use. So:

> Once a chunk is applied, the table holds every picture whose presentation index is below
> `covered_to`.

`append` checks it in two ways. The table must have at least `covered_to` pictures. No picture of a
later chunk may have a pts at or below the pts of picture `covered_to - 1`. Rows of pictures above
`covered_to` are allowed. Their indices are not final, so they get no shot yet. Two AUs never share
a pts, across all chunks.

## Which rows a chunk holds

How many packets a decoder has taken in when a shot becomes final depends on the decoder and the
GPU. A producer must not write "the rows seen so far", or a rerun on another machine would give
other chunks. The rule for every producer:

- A chunk holds the shortest run of the remaining rows after which the chunk rule holds. That is up
  to the highest decode index among the pictures below its `covered_to`.
- The last chunk holds all remaining rows.

`LiveManifest::cut_chunk` applies this rule, and every producer uses it. `append` demands only the
chunk rule. It accepts a chunk with more rows.

## Reader

`LiveManifest` holds the header and the chunks so far. `append` takes the next chunk or refuses it
and changes nothing. The cost of one call follows the chunk and the held pictures above the old
`covered_to`, not the table.

| Refusal | Error | Code |
|---|---|---:|
| a chunk that is already held | `Error::LiveChunkHeld` | 9 |
| a chunk after a missing one | `Error::LiveChunkGap` | 10 |
| everything else | `Error::Manifest` | 8 |

A caller that can get a chunk twice skips code 9. The reader keeps the first one and does not
compare the two. A chunk of another file is always code 8.

`matches_playback(&PlaybackManifest)` compares a complete live manifest with the finished one and
names the first difference. It leaves out the sidecar's version and digest and the `rpu.level6`
fields in `provisional`. A producer runs it on its own reader before it writes the last chunk.

## `mkvdovi manifest --live-dir`

`mkvdovi manifest <input> --live-dir <dir>` writes the parts of a live manifest while the analyzer
measures, and the [playback manifest](PLAYBACK_MANIFEST.md#mkvdovi-manifest) at the end as without
the flag. With `--read-url` this starts while the film is still being downloaded. Code:
`mkvdovi/src/pipeline/manifest/live/`.

| File in `<dir>` | When it appears |
|---|---|
| `header.json` | once the analyzer knows the crop, before the first shot is final |
| `chunk-000000.json`, `chunk-000001.json`, ... | once every shot of the chunk is final |
| the chunk with `last: true` | after the finished manifest is written |

- Before the header the analyzer looks for the active picture area at places between 15 and 85 % of
  the film. So with `--read-url` the server must fetch a read far ahead of the download at once, as the
  subtitles add-on's does. Behind a server that only loads from front to back, nothing is written until
  the download has passed the last of these places.
- Each file is written under `<name>.tmp` and then renamed. A `.json` file is complete from the
  moment its name is there.
- A chunk closes at the first final shot that brings it to 240 pictures or more. The film's last
  shot never closes one, because the last chunk needs a shot. It takes everything that is left.
- For HDR10 the looks `auto` and a look file take light levels from three shots on each side. A
  shot goes out once those are final. `l3`, no look and HLG do not wait.
- The borders depend on the shots and their order, never on time. The same film gives the same
  files on every machine with the same versions, analyzer build and settings.
- The header's `rpu` comes from the conversion's configuration phase, run before the first shot. A
  MaxCLL or MaxFALL that the source does not state gets mkvdovi's default there (1000 and 400 nits)
  and is listed in `provisional`.
- mkvdovi reads its own chunks back and runs `matches_playback` before it writes the last one. On a
  difference it warns and writes no last chunk. The finished manifest is written all the same.
- Once the checks below have passed, a problem with the parts never fails the run. A directory or a
  chunk that cannot be written, or an analyzer that stops its
  [live log](FORMAT_COMPATIBILITY.md#live-log), ends them with a warning.

`--live-dir` measures afresh, because the parts come from the analyzer's live log. Only a run whose
live part could not start may use measurements that are already there, as without the option. The log
stays in the work directory as `<stem>.live-<n>.jsonl`. These runs are refused before the analysis:

- `<dir>` cannot be read, is not empty, another run has taken it, or another file of the run would go
  into it. A rerun needs a new directory. The empty `header.json.tmp` marks a directory as taken until
  the header is written.
- The shots come from `--rpu`.
- `--analysis-quality fast`, which skips frames.

The last line of the output says how it ended. `--quiet` leaves it out.

| Last line | Finished manifest | Exit status |
|---|---|---:|
| `Live manifest: <n> chunks written to <dir>, the last one included.` | written | 0 |
| `Live manifest: <n> chunks written to <dir>, without the last one.` | written | 0 |
| the same line, after a line that gives the reason | not written | 1 |
| the reason of a final refusal, after that line | not written | 65 |

A run that is refused before the analysis prints only its reason and writes nothing into `<dir>`.

### Dolby Vision films

A film of [Dolby Vision input](PLAYBACK_MANIFEST.md#dolby-vision-input-ws49) gets its parts like an
HDR10 film, and so does a run with `--light`
([details](PLAYBACK_MANIFEST.md#a-dolby-vision-film-without-a-gpu---light-ws427)), WS4.28:

- With `--light` a shot is final once its keyframes are measured and, where they do not settle it, its
  other pictures too. The shots are the studio's, so no later picture can move a cut.
- With `--light` the header's `class` is `approximate` and `analysis.sampling` names the sampling. A
  full measurement has the class of an HDR10 film's. Either way the header is made only when the
  analyzer's log is of the kind of measurement the run asked for.
- `provisional` is empty with `--light`: a part of the pictures says nothing about the film's MaxCLL
  and MaxFALL, so the header has the values of the finished manifest.
- The look is the one the run was started with. A look that an advisor chooses from the whole film
  comes with a later manifest.

## Matching

`AuMatcher::from_live(manifest)` takes the live manifest, and `AuMatcher::append` adds chunks to it
during playback. The matcher owns the manifest, so its table and the chunks cannot drift apart. The
checks are those of the [matching rule](PLAYBACK_MANIFEST.md#matching-rule-dovi_rpu_buildermanifest)
in the same code. One verdict is new: `AuVerdict::Pending`.

`Pending` means that no chunk answers for this AU yet. It leaves the matcher as it was. The player
can ask again for the same AU after each chunk. Once a chunk answers for the AU, the verdict is that
of the finished manifest. A playback manifest and a complete live manifest never give `Pending`.

| State of the matcher | AU | Verdict |
|---|---|---|
| any | laced | rejected |
| continuous read | the next row is not there | `Pending`; rejected as order when the table has this pts; past the end when complete |
| continuous read | the next row has another pts | rejected: order or unknown pts |
| waiting for an IRAP | unknown pts, complete | rejected: unknown pts |
| waiting for an IRAP | unknown pts, at or below picture `covered_to - 1` | `Fallback` |
| waiting for an IRAP | unknown pts otherwise | `Pending` |
| any | known row with another size or IRAP CRC | rejected, also above `covered_to` |
| waiting for an IRAP | known, not an IRAP | `Fallback` |
| continuous read | known packet without a picture | `Fallback` |
| any | known picture at or above `covered_to` | `Pending` |
| any | known picture below `covered_to` | the L1 of its shot, as v1 |

An unknown pts in the finished part can only be a packet without a picture that a later chunk names,
so it gets the fallback. In another file it could be a picture. The first IRAP that the table knows
then shows it, and nothing is injected before that.

The size and the CRC are checked before the last four rows apply. A rejection stays for the rest of
the playback, also after `append`.

A player has two ways to handle `Pending`:

- It waits for the next chunk, appends it and asks again for the same AU.
- It writes its own fallback RPU for this AU, calls `skip_pending()` and goes on with the next AU.
  The matcher then waits for an IRAP, as after a seek. It joins again at the next IRAP that lies in
  finished shots.

## Limits

- Chunk borders depend on content, never on time. A producer closes a chunk after a number of
  pictures or shots, so a rerun on the same file gives identical chunks. A server that stores
  them can then accept an identical repeat and refuse a different one. `append` does not compare
  them: it refuses every index it already holds.
- A shot is final only after it ends. A long shot therefore holds back everything after its start.
- `l1_policy` `rpu-bin` has no live form: an import reads a finished `RPU.bin`.
