//! What [`LiveManifest::append`] refuses, and that a refusal changes nothing.

use super::*;

fn debug(live: &LiveManifest) -> String {
    format!("{live:?}")
}

/// Holds the first `held` chunks, appends the next one after `edit`, and expects a refusal with this
/// code that says `needle`. Afterwards the manifest is as before, and takes the right chunks.
fn refused_from(
    title: &PlaybackManifest,
    cuts: &[(usize, usize)],
    held: usize,
    edit: impl FnOnce(&mut LiveChunk),
    (code, needle): (i32, &str),
) {
    let chunks = chunks(title, cuts);
    let mut live = live(title, &chunks, held);
    let before = debug(&live);
    let mut chunk = chunks.get(held).or(chunks.last()).unwrap().clone();
    edit(&mut chunk);
    let error = live.append(&chunk).unwrap_err();
    assert_eq!(error.code(), code, "{error}");
    let message = error.to_string();
    assert!(message.contains(needle), "'{needle}' not in: {message}");
    assert_eq!(debug(&live), before, "{needle}");
    for chunk in &chunks[held..] {
        live.append(chunk).unwrap();
    }
    live.matches_playback(title).unwrap();
}

/// The second of three chunks: shots 1 and 2 (pictures 5 to 14), AUs 6 to 14.
fn refused(edit: impl FnOnce(&mut LiveChunk), needle: &str) {
    refused_from(&hdr10(), &[(1, 6), (3, 15)], 1, edit, (8, needle));
}

#[test]
fn a_repeat_a_gap_and_a_chunk_after_the_last_have_their_own_refusals() {
    let cuts = [(1, 6), (3, 15)];
    let title = &hdr10();
    let to = |index: u64| move |chunk: &mut LiveChunk| chunk.index = index;
    let held = (9, "live chunk 0 is already held; the next is 1");
    refused_from(title, &cuts, 1, to(0), held);
    let gap = (10, "live chunk 2 leaves a gap; the next is 1");
    refused_from(title, &cuts, 1, to(2), gap);
    let gap = (10, "live chunk 1 leaves a gap; the next is 0");
    refused_from(title, &cuts, 0, to(1), gap);
    // After the last chunk: a repeat is still a repeat, and nothing new follows.
    let held = (9, "live chunk 2 is already held; the next is 3");
    refused_from(title, &cuts, 3, |_| (), held);
    let after = (8, "chunk 3 comes after the last chunk");
    refused_from(title, &cuts, 3, to(3), after);
    let after = (8, "chunk 4 comes after the last chunk");
    refused_from(title, &cuts, 3, to(4), after);
    // Another file's chunk is refused as such, not as a repeat that the caller skips.
    let other = |chunk: &mut LiveChunk| {
        chunk.lookup_key = "0".repeat(64);
        chunk.index = 0;
    };
    refused_from(title, &cuts, 1, other, (8, "it belongs to another file"));
}

#[test]
fn rows_and_shots_must_go_on_where_the_last_chunk_ended() {
    refused(
        |chunk| chunk.start = 7,
        "aus.start is 7, and the chunks so far hold 6 AUs",
    );
    refused(|chunk| chunk.start = 5, "aus.start is 5");
    // Shot 1 starts at picture 5.
    let ended = "not at 5, where the shots so far end";
    refused(|chunk| chunk.shots[0].start = 6, ended);
    refused(|chunk| chunk.shots[0].start = 4, ended);
    let whole = |edit: fn(&mut LiveChunk), needle: &str| {
        refused_from(&hlg(), &[], 0, edit, (8, needle));
    };
    whole(|chunk| chunk.shots[0].start = 1, "starts at 1, not at 0");
}

#[test]
fn the_chunk_rule() {
    // AUs 0 to 14 are the pictures 0 to 14.
    refused(
        |chunk| chunk.covered_to = 16,
        "covered_to is 16, and the table has only 15 pictures",
    );
    // AU 5 is picture 3, a late B-frame. With AUs 0 to 4 the table has 5 pictures, but not the
    // first 5: AU 3 (picture 6) stands in for it.
    let title = &hlg();
    let chunks = chunks(title, &[(1, 5)]);
    assert_eq!((rank(3), rank(5)), (Some(6), Some(3)));
    let mut live = live(title, &chunks, 1);
    let before = debug(&live);
    let error = live.append(&chunks[1]).unwrap_err().to_string();
    let needle = format!(
        "AU 5 is a picture with pts {}, and the chunks before it covered every picture up to pts {}",
        pts(5),
        pts(3)
    );
    assert!(error.contains(&needle), "{error}");
    assert_eq!(debug(&live), before);
    // The border is the last covered picture, AU 11: one tick below it is late, one above is not.
    let chunks = self::chunks(title, &[(3, 15)]);
    for (pts, late) in [(pts(11) - 1, true), (pts(11) + 1, false)] {
        let mut chunk = chunks[1].clone();
        // AU 15 as a picture, the title's 32nd.
        chunk.aus.non_picture.remove(0);
        chunk.aus.pts[0] = pts;
        chunk.covered_to += 1;
        let result = self::live(title, &chunks, 1).append(&chunk);
        assert_eq!(result.is_err(), late, "{result:?}");
    }
}

#[test]
fn two_aus_never_share_a_pts() {
    // Within a chunk, and with a row of the chunk before: a covered one and AU 3, an open one.
    refused(|chunk| chunk.aus.pts[1] = pts(6), "two AUs have pts");
    refused(
        |chunk| chunk.aus.pts[8] = pts(0),
        &format!("two AUs have pts {}", pts(0)),
    );
    refused(
        |chunk| chunk.aus.pts[8] = pts(3),
        &format!("two AUs have pts {}", pts(3)),
    );
    // Also for a packet without a picture: AU 15 is the first row of chunk 2.
    let same = |chunk: &mut LiveChunk| chunk.aus.pts[0] = pts(11);
    let needle = format!("two AUs have pts {}", pts(11));
    refused_from(&hlg(), &[(1, 6), (3, 15)], 2, same, (8, &needle));
}

#[test]
fn row_indices_are_absolute() {
    let title = &hlg();
    let last = |edit: fn(&mut LiveChunk), needle: &str| {
        refused_from(title, &[(3, 15)], 1, edit, (8, needle));
    };
    last(
        |chunk| chunk.aus.non_picture = vec![0, 6],
        "aus.non_picture[0] = 0 is below 15",
    );
    last(
        |chunk| chunk.aus.non_picture = vec![15, 33],
        "aus.non_picture[1] = 33 is not below 33",
    );
    last(
        |chunk| chunk.aus.irap_crc32[0].0 = 1,
        "aus.irap_crc32[0] = 1 is below 15",
    );
    last(
        |chunk| chunk.aus.irap_crc32[0].0 = 15,
        "aus.irap_crc32 names non-picture AU 15",
    );
    last(|chunk| chunk.start = u64::MAX, "aus.start is out of range");
}

#[test]
fn the_last_chunk_covers_every_picture() {
    let early = |chunk: &mut LiveChunk| chunk.last = true;
    refused_from(
        &hdr10(),
        &[(1, 6), (3, 15), (4, 23)],
        2,
        early,
        (8, "the last chunk covers 20 of 21 pictures"),
    );
    // `leading_skipped` is checked against the whole title, as in version 1.
    let mut title = hlg();
    title.leading_skipped = PICTURES;
    live(&title, &chunks(&title, &[(1, 6)]), 2);
    title.leading_skipped = PICTURES + 1;
    let chunks = chunks(&title, &[(1, 6)]);
    let error = live(&title, &chunks, 1).append(&chunks[1]).unwrap_err();
    assert!(
        error.to_string().contains("leading_skipped is above"),
        "{error}"
    );
}

#[test]
fn trims_come_exactly_with_a_look_and_keep_its_blocks() {
    refused(
        |chunk| chunk.trims = None,
        "the chunk has no look, and the header has one",
    );
    let give = |chunk: &mut LiveChunk| chunk.trims = Some(vec![trims(0); chunk.shots.len()]);
    let none = "the chunk has a look, and the header has none";
    refused_from(&hlg(), &[(1, 6)], 1, give, (8, none));

    // Every shot of the chunk without the L2 that shot 0 has.
    let edit_all = |edit: fn(&mut ShotTrims)| {
        move |chunk: &mut LiveChunk| chunk.trims.iter_mut().flatten().for_each(edit)
    };
    let blocks = "look shot 1 carries other blocks than shot 0";
    refused(edit_all(|trims| trims.l2.clear()), blocks);
    refused(edit_all(|trims| trims.l3 = None), blocks);
    refused(edit_all(|trims| trims.l8.reverse()), blocks);
    // Within the chunk the first shot decides, so its own rules find the second one.
    let second = |chunk: &mut LiveChunk| chunk.trims.as_mut().unwrap()[1].l2.clear();
    refused(second, "look shot 1 carries other blocks than shot 0");
    let short = |chunk: &mut LiveChunk| drop(chunk.trims.as_mut().unwrap().pop());
    refused(short, "the look has 1 shots, the chunk 2");
    let long = |chunk: &mut LiveChunk| chunk.trims.as_mut().unwrap().push(trims(3));
    refused(long, "the look has 3 shots, the chunk 2");
    refused(
        edit_all(|trims| *trims = ShotTrims::default()),
        "the look has no trims",
    );
    // Only the builder knows that a code is too wide. The index is the manifest's.
    let wide = |chunk: &mut LiveChunk| {
        chunk.trims.as_mut().unwrap()[1].l8[0].trim_slope = 4096;
    };
    refused(wide, "look shot 2 cannot be built");
}

#[test]
fn a_growing_manifest_says_how_far_it_reaches() {
    let title = &hdr10();
    let chunks = chunks(title, &[(1, 6), (3, 15), (6, 33)]);
    let mut live = live(title, &chunks, 0);
    assert_eq!((live.covered_to(), live.next_chunk()), (0, 0));
    assert!(live.shots().is_empty() && !live.is_complete());
    assert_eq!(live.shot_trims(0), None);
    let reached: Vec<_> = chunks
        .iter()
        .map(|chunk| {
            let added = live.append(chunk).unwrap();
            assert_eq!(added.covered_to, live.covered_to());
            assert_eq!(added.complete, live.is_complete());
            assert_eq!(added.shots.end, live.shots().len());
            assert_eq!(live.shot_trims(added.shots.end), None);
            assert!(live.shot_trims(added.shots.end - 1).is_some());
            (added.aus, added.shots, added.covered_to, live.next_chunk())
        })
        .collect();
    // The last chunk has a shot and no row.
    assert_eq!(
        reached,
        [
            (0..6, 0..1, 5, 1),
            (6..15, 1..3, 15, 2),
            (15..33, 3..6, 30, 3),
            (33..33, 6..7, 31, 4),
        ]
    );
    assert!(live.is_complete());
    assert_eq!(live.shots(), title.shots);
    let all = (0..7).map(|shot| live.shot_trims(shot as usize).cloned());
    assert_eq!(
        all.collect::<Vec<_>>(),
        (0..7).map(trims).map(Some).collect::<Vec<_>>()
    );

    // Without a look the trims are empty, as in version 1.
    let title = &hlg();
    let live = self::live(title, &self::chunks(title, &[(1, 6)]), 1);
    assert_eq!(live.shot_trims(0), Some(&ShotTrims::default()));
    assert_eq!(live.shot_trims(1), None);
}

#[test]
fn a_live_manifest_checks_the_file_and_track_as_version_1() {
    let title = &hlg();
    let live = live(title, &chunks(title, &[]), 0);
    let (source, track) = (&title.source, &title.track);
    let digest = &source.head_sha256;
    assert!(live.check_source(source.size_bytes, digest, digest).is_ok());
    assert!(live.check_source(1, digest, digest).is_err());
    let codec_private = &track.codec_private_sha256;
    let check = |width| live.check_track(codec_private, width, track.height, track.time_base);
    assert!(check(track.width).is_ok());
    assert!(check(1920).is_err());
    assert!(live.check_composer(HlgComposer::Bt2100).is_ok());
    assert!(live.check_composer(HlgComposer::Preset).is_err());
}
