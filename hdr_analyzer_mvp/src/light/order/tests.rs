//! The oracle for the order of the pictures is a decoder that gets the same packets.

use ffmpeg_next::frame;

use super::*;
use crate::light::clip_fixtures::{
    annex_b, annex_b_units, encode, mux, require_clip_tools, unit_type, with_data, Clip,
};

const OPEN_GOP: &str = "keyint=8:min-keyint=8:open-gop=1:bframes=3";
const CLOSED_GOP: &str = "keyint=8:min-keyint=8:open-gop=0:radl=2:bframes=3";
const TRAIL_R: u8 = 1;
const RADL: std::ops::RangeInclusive<u8> = 6..=7;
const RASL: std::ops::RangeInclusive<u8> = 8..=9;
const CRA: u8 = 21;

fn clip(options: &str) -> Clip {
    let directory = tempfile::tempdir().unwrap();
    let stream = encode(directory.path(), 40, options);
    Clip::read(&mux(directory.path(), "order", &stream))
}

/// pts of the frames in the decoder's output order.
fn decoded(clip: &Clip) -> Vec<i64> {
    let context = codec::context::Context::from_parameters(clip.parameters.clone()).unwrap();
    let mut decoder = context.decoder().video().unwrap();
    let mut output = Vec::new();
    let mut picture = frame::Video::empty();
    for packet in &clip.packets {
        decoder.send_packet(packet).unwrap();
        while decoder.receive_frame(&mut picture).is_ok() {
            output.push(picture.pts().unwrap());
        }
    }
    decoder.send_eof().unwrap();
    while decoder.receive_frame(&mut picture).is_ok() {
        output.push(picture.pts().unwrap());
    }
    output
}

fn follow(clip: &Clip) -> Result<StreamOrder> {
    let mut order = StreamOrder::new(&clip.parameters)?;
    for packet in &clip.packets {
        order.observe(packet.pts().unwrap(), packet)?;
    }
    Ok(order)
}

fn refusal(clip: &Clip) -> String {
    match follow(clip) {
        Ok(_) => panic!("the stream should be refused"),
        Err(error) => error.to_string(),
    }
}

/// Replaces packet `index` by one with the given change of its bytes.
fn change(clip: &mut Clip, index: usize, change: impl FnOnce(&mut Vec<u8>)) {
    let mut data = clip.packets[index].data().unwrap().to_vec();
    change(&mut data);
    clip.packets[index] = with_data(&clip.packets[index], &data);
}

/// Offset of the first unit of `kind` in a length-prefixed packet.
fn offset_of(data: &[u8], kind: u8) -> usize {
    let units = split(data, 4).unwrap();
    let unit = units.iter().find(|unit| unit.kind == kind).unwrap();
    unit.data.as_ptr() as usize - data.as_ptr() as usize
}

fn first_of(clip: &Clip, wanted: impl Fn(u8) -> bool) -> usize {
    // Not the first picture, which starts every stream.
    1 + clip.slice_types()[1..]
        .iter()
        .position(|&kind| wanted(kind))
        .expect("the clip has such a picture")
}

fn append_unit(kind: u8) -> impl FnOnce(&mut Vec<u8>) {
    move |data| data.extend([0, 0, 0, 2, kind << 1, 1])
}

#[test]
fn the_order_is_the_decoders_with_leading_pictures_and_repeated_headers() {
    require_clip_tools!();
    for (options, leading) in [(OPEN_GOP, RASL), (CLOSED_GOP, RADL)] {
        let clip = clip(options);
        assert!(clip.slice_types().iter().any(|kind| leading.contains(kind)));
        let headers = |packet: &Packet| {
            let units = split(packet.data().unwrap(), 4).unwrap();
            units.iter().filter(|unit| unit.kind == 33).count()
        };
        assert_eq!(clip.packets.iter().map(headers).sum::<usize>(), 5);

        let order = follow(&clip).unwrap();
        assert!(order.changed_sets().is_none(), "repeats are no change");
        assert_eq!((order.pictures(), order.leading_skipped()), (40, 0));
        let output = order.into_output();
        assert_eq!(output.len(), 40);
        assert_eq!(output, decoded(&clip));
        // Decode order differs, so the test would notice packets passed through.
        let packets: Vec<i64> = clip.packets.iter().map(|p| p.pts().unwrap()).collect();
        assert_ne!(output, packets);
    }
}

/// The stream starts at a CRA in the middle of an open-GOP clip: its RASL pictures are packets
/// of the file, and no decoder outputs them.
#[test]
fn the_skipped_leading_pictures_are_not_output() {
    require_clip_tools!();
    let mut clip = clip(OPEN_GOP);
    clip.packets.drain(..first_of(&clip, |kind| kind == CRA));
    let mut order = StreamOrder::new(&clip.parameters).unwrap();
    let mut flags = Vec::new();
    for packet in &clip.packets {
        let picture = order.observe(packet.pts().unwrap(), packet).unwrap();
        flags.push(picture.unwrap().skipped);
    }
    let skipped = flags.iter().filter(|&&skipped| skipped).count();
    assert!(skipped > 0);
    assert_eq!(flags[1..=skipped], vec![true; skipped]);
    assert_eq!(order.leading_skipped(), skipped as u64);
    let output = order.into_output();
    assert_eq!(output.len(), clip.packets.len() - skipped);
    assert_eq!(output, decoded(&clip));
}

/// Picture order counts start again at 0 in the second clip.
#[test]
fn a_second_sequence_follows_the_first_with_and_without_an_end_marker() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let stream = encode(directory.path(), 20, OPEN_GOP);
    let file = mux(directory.path(), "two", &[stream.clone(), stream].concat());
    let mut clip = Clip::read(&file);
    assert_eq!(follow(&clip).unwrap().into_output(), decoded(&clip));
    let second = first_of(&clip, |kind| IDR.contains(&kind));
    assert_eq!(second, 20);
    for marker in END_OF_SEQUENCE {
        change(&mut clip, second - 1, append_unit(marker));
        let order = follow(&clip).unwrap();
        assert_eq!(order.pictures(), 40);
        assert_eq!(order.into_output(), decoded(&clip));
    }
    // The last picture of the file may carry one too.
    change(&mut clip, 39, append_unit(36));
    assert_eq!(follow(&clip).unwrap().pictures(), 40);
}

/// Two clips with the same SPS and another PPS of the same id. mkvmerge keeps only one of the two
/// in the codec record, so a decoder that starts in the other clip must be told its PPS.
#[test]
fn a_pps_the_codec_record_does_not_hold_is_kept_for_decoders() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let streams = ["signhide=1", "signhide=0:cbqpoffs=3"]
        .map(|pps| encode(directory.path(), 8, &format!("{CLOSED_GOP}:{pps}")));
    let pps = streams.each_ref().map(|stream| {
        let mut units = annex_b_units(stream).into_iter();
        units.find(|unit| unit_type(unit) == 34).unwrap()
    });
    assert_ne!(pps[0], pps[1]);
    let clip = Clip::read(&mux(directory.path(), "pps", &streams.concat()));
    let record = crate::ffmpeg_io::codec_extradata(&clip.parameters);
    let units = hvcc_units(&record).unwrap();
    let recorded = units.iter().find(|unit| unit.kind == 34).unwrap().data;

    let mut order = StreamOrder::new(&clip.parameters).unwrap();
    let mut kept = 0;
    for (index, packet) in clip.packets.iter().enumerate() {
        order.observe(packet.pts().unwrap(), packet).unwrap();
        let in_force = pps[index / 8].as_slice();
        let Some(sets) = order.changed_sets() else {
            assert_eq!(in_force, recorded, "packet {index}");
            continue;
        };
        assert_ne!(in_force, recorded, "packet {index}");
        kept += 1;
        let units = split(&sets, 4).unwrap();
        let kinds: Vec<u8> = units.iter().map(|unit| unit.kind).collect();
        assert_eq!(kinds, [32, 33, 34]);
        assert_eq!(units[2].data, in_force);
    }
    assert_eq!(kept, 8, "one of the two clips");
}

#[test]
fn a_stream_that_loses_pictures_in_every_decoder_is_refused() {
    require_clip_tools!();
    let mut late = clip(OPEN_GOP);
    late.packets.remove(0);
    let error = follow(&late).err().unwrap();
    assert!(error.is::<LosesPictures>());
    assert!(
        error.to_string().contains("start with a keyframe"),
        "{error}"
    );
    // Nothing is lost when only a keyframe is left in front.
    let mut keyframe = clip(OPEN_GOP);
    let entry = first_of(&keyframe, |kind| kind == CRA);
    keyframe.packets.drain(..entry);
    assert!(follow(&keyframe).is_ok());

    let mut reserved = clip(OPEN_GOP);
    let index = first_of(&reserved, |kind| kind == TRAIL_R);
    change(&mut reserved, index, |data| data[4] = 22 << 1);
    let error = follow(&reserved).err().unwrap();
    assert!(error.is::<LosesPictures>());
    assert!(error.to_string().contains("slice type 22"), "{error}");
}

#[test]
fn what_makes_a_decoder_drop_or_reorder_pictures_is_refused() {
    require_clip_tools!();
    // An end marker before a CRA makes the decoder skip the RASL pictures of the CRA.
    for marker in END_OF_SEQUENCE {
        let mut clip = clip(OPEN_GOP);
        let entry = first_of(&clip, |kind| kind == CRA);
        change(&mut clip, entry - 1, append_unit(marker));
        assert!(decoded(&clip).len() < clip.packets.len());
        assert!(refusal(&clip).contains("end of a sequence"));
    }

    let mut splice = clip(OPEN_GOP);
    let entry = first_of(&splice, |kind| kind == CRA);
    change(&mut splice, entry, |data| {
        let slice = offset_of(data, CRA);
        data[slice] = 16 << 1;
    });
    assert!(refusal(&splice).contains("BLA"));

    let mut dropping = clip(CLOSED_GOP);
    let entry = first_of(&dropping, |kind| IDR.contains(&kind));
    let kind = dropping.slice_types()[entry];
    change(&mut dropping, entry, |data| {
        let slice = offset_of(data, kind);
        data[slice + 2] |= 0x40;
    });
    assert!(refusal(&dropping).contains("drop the pictures"));

    let mut double = clip(OPEN_GOP);
    let next = double.packets.remove(2);
    change(&mut double, 1, |data| data.extend(next.data().unwrap()));
    assert!(refusal(&double).contains("starts 2 pictures"));

    let mut cut = clip(OPEN_GOP);
    change(&mut cut, 3, |data| data.truncate(data.len() - 1));
    assert!(refusal(&cut).contains("longer than its packet"));
}

/// The flag is bit 4 of the first payload byte when both ids are 0, as x265 writes them.
const OUTPUT_FLAG: u8 = 0x10;

#[test]
fn an_output_flag_or_a_new_sps_is_refused_wherever_it_is() {
    require_clip_tools!();
    let mut in_packet = clip(OPEN_GOP);
    let entry = first_of(&in_packet, |kind| kind == CRA);
    change(&mut in_packet, entry, |data| {
        let pps = offset_of(data, 34);
        data[pps + 2] |= OUTPUT_FLAG;
    });
    assert!(refusal(&in_packet).contains("not for output"));

    let mut in_record = clip(OPEN_GOP);
    let record = crate::ffmpeg_io::codec_extradata(&in_record.parameters);
    let units = hvcc_units(&record).unwrap();
    let pps = units.iter().find(|unit| unit.kind == 34).unwrap();
    let offset = pps.data.as_ptr() as usize - record.as_ptr() as usize + 2;
    // SAFETY: the record is live and `offset` lies inside it.
    unsafe { *(*in_record.parameters.as_mut_ptr()).extradata.add(offset) |= OUTPUT_FLAG };
    assert!(refusal(&in_record).contains("not for output"));

    let mut new_sps = clip(OPEN_GOP);
    change(&mut new_sps, entry, |data| {
        // The last bits of the SPS, after everything a slice header needs.
        let sps = offset_of(data, 33);
        let length = u32::from_be_bytes(data[sps - 4..sps].try_into().unwrap()) as usize;
        data[sps + length - 1] ^= 0x40;
    });
    assert!(refusal(&new_sps).contains("parameters change"));
}

#[test]
fn timestamps_that_contradict_the_order_are_refused() {
    require_clip_tools!();
    let mut swapped = clip(OPEN_GOP);
    let (first, second) = (swapped.packets[2].pts(), swapped.packets[3].pts());
    swapped.packets[2].set_pts(second);
    swapped.packets[3].set_pts(first);
    assert!(refusal(&swapped).contains("contradicts"));

    let mut repeated = clip(OPEN_GOP);
    let mut again = repeated.packets[1].clone();
    again.set_pts(Some(10_000));
    repeated.packets.insert(2, again);
    assert!(refusal(&repeated).contains("repeats picture order count"));

    let mut early = clip(CLOSED_GOP);
    let entry = first_of(&early, |kind| IDR.contains(&kind));
    early.packets[entry].set_pts(Some(1));
    assert!(refusal(&early).contains("before the end of the previous"));

    // A picture of the next group of pictures, moved in front of its keyframe.
    let mut moved = clip(OPEN_GOP);
    let entry = first_of(&moved, |kind| kind == CRA);
    let after = entry
        + moved.slice_types()[entry..]
            .iter()
            .position(|&kind| kind == TRAIL_R)
            .unwrap();
    let picture = moved.packets.remove(after);
    moved.packets.insert(entry, picture);
    assert!(refusal(&moved).contains("shown before an earlier picture"));
}

/// An Annex B stream has no codec record that a decoder could start from.
#[test]
fn a_track_without_a_codec_record_is_refused() {
    require_clip_tools!();
    let directory = tempfile::tempdir().unwrap();
    let stream = encode(directory.path(), 4, OPEN_GOP);
    let raw = directory.path().join("raw.hevc");
    std::fs::write(&raw, annex_b(&annex_b_units(&stream))).unwrap();
    let clip = Clip::read(&raw);
    assert!(refusal(&clip).contains("no hvcC record"));
}
