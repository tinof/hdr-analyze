//! [`LiveManifest::cut_chunk`]: the same chunks from every producer.

use super::*;

/// The first `rows` rows of the title's AU table, as a producer has them so far.
fn seen(title: &PlaybackManifest, rows: usize) -> Aus {
    let below = |au: &u64| *au < rows as u64;
    let aus = &title.aus;
    Aus {
        pts: aus.pts[..rows].to_vec(),
        size: aus.size[..rows].to_vec(),
        non_picture: aus.non_picture.iter().copied().filter(below).collect(),
        irap_crc32: aus
            .irap_crc32
            .iter()
            .copied()
            .filter(|entry| below(&entry.0))
            .collect(),
    }
}

/// Every chunk of every split holds the fewest rows that the chunk rule allows, for each number of
/// rows that a decoder may have taken in by then.
#[test]
fn the_rows_a_producer_has_beyond_a_chunk_do_not_change_it() {
    for title in &titles() {
        for cuts in cuts_in_many(0) {
            let expected = chunks(title, &cuts);
            let mut live = live(title, &expected, 0);
            for chunk in &expected {
                let fewest = match chunk.last {
                    true => AUS,
                    false => rows_for(chunk.covered_to),
                };
                for rows in fewest..=AUS {
                    let cut = live
                        .cut_chunk(
                            &seen(title, rows),
                            chunk.shots.clone(),
                            chunk.covered_to,
                            chunk.trims.clone(),
                            chunk.last,
                        )
                        .unwrap();
                    assert_eq!(&cut, chunk, "{cuts:?} with {rows} rows");
                }
                live.append(chunk).unwrap();
            }
            live.matches_playback(title).unwrap();
        }
    }
}

/// A chunk before the last can need no row, and the last one takes rows that no picture needs.
#[test]
fn a_chunk_without_a_row_and_a_last_one_with_a_trailing_packet() {
    let mut title = hlg();
    title.aus.pts.push(i64::MAX);
    title.aus.size.push(2);
    title.aus.non_picture.push(33);
    title.validate().unwrap();
    // Chunk 0 took every row of a picture although only 30 pictures have a final shot.
    let mut chunks = chunks(&hlg(), &[(6, 33)]);
    assert_eq!(chunks[1].aus, Aus::default());
    let mut live = live(&title, &chunks, 1);
    let cut = |live: &LiveManifest, last| {
        let shots = title.shots[6..].to_vec();
        live.cut_chunk(&title.aus, shots, 31, None, last).unwrap()
    };
    chunks[1].last = false;
    assert_eq!(cut(&live, false), chunks[1]);
    let last = cut(&live, true);
    assert_eq!((last.start, &last.aus.pts[..]), (33, &[i64::MAX][..]));
    assert_eq!(last.aus.non_picture, [33]);
    live.append(&last).unwrap();
    live.matches_playback(&title).unwrap();
}

#[test]
fn a_table_that_is_too_short_or_broken_is_refused() {
    let title = &hdr10();
    let live = live(title, &chunks(title, &[(1, 6)]), 1);
    let cut = |table: &Aus, covered_to, trims: Option<Vec<ShotTrims>>| {
        let shots = title.shots[1..2].to_vec();
        let chunk = live.cut_chunk(table, shots, covered_to, trims, false);
        chunk.map_err(|error| error.to_string())
    };
    let trims = || Some(vec![trims(1)]);
    assert!(cut(&title.aus, 11, trims()).is_ok());
    let refused = |table: &Aus, covered_to, needle: &str| {
        let error = cut(table, covered_to, trims()).unwrap_err();
        assert!(error.contains(needle), "'{needle}' not in: {error}");
    };
    // AUs 0 to 9 are 10 pictures, and picture 9 decodes at AU 10.
    refused(
        &seen(title, 10),
        11,
        "covered_to is 11, and the producer's table has only 10",
    );
    refused(
        &seen(title, 5),
        11,
        "has 5 pts and 5 sizes, and the chunks so far hold 6 AUs",
    );
    let mut broken = title.aus.clone();
    broken.size.pop();
    refused(&broken, 11, "has 33 pts and 32 sizes");
    // Without the check AU 8 would be left out of the chunk's list, and pass as a picture.
    let mut broken = title.aus.clone();
    broken.non_picture = vec![7, 30, 8];
    refused(&broken, 11, "aus.non_picture is not strictly rising");
    let mut broken = title.aus.clone();
    broken.irap_crc32.reverse();
    refused(&broken, 11, "aus.irap_crc32 is not strictly rising");
    // The shots and trims are the chunk's own rules.
    refused(&title.aus, 5, "a shot starts at 5, not below 5 pictures");
    let error = cut(&title.aus, 11, Some(Vec::new())).unwrap_err();
    assert!(
        error.contains("the look has 0 shots, the chunk 1"),
        "{error}"
    );
}
