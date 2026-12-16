use super::*;

fn decode(bytes: &[u8]) -> (png::Info<'static>, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes.to_vec()));
    let mut reader = decoder.read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut data).unwrap();
    (reader.info().clone(), data)
}

/// PQ codes by BT.2100's table: 10,000 nits is full scale, 100 nits 0.5081 (to four decimals,
/// so within 3.3 of 65535 x 0.5081), 0 nits 0; 12,000 nits clips and is counted.
#[test]
fn target_frames_are_16_bit_pq_with_cicp() {
    let pixels = [[10_000.0, 100.0, 0.0], [12_000.0, 0.0, 0.0]];
    let (bytes, clipped) = pq_png(2, 1, &pixels).unwrap();
    assert_eq!(clipped, 1);
    let (info, data) = decode(&bytes);
    assert_eq!(
        (info.bit_depth, info.color_type),
        (BitDepth::Sixteen, ColorType::Rgb)
    );
    let cicp = info.coding_independent_code_points.unwrap();
    assert_eq!(
        (
            cicp.color_primaries,
            cicp.transfer_function,
            cicp.matrix_coefficients,
            cicp.is_video_full_range_image
        ),
        (9, 16, 0, true)
    );
    let codes: Vec<u16> = data
        .chunks(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    assert_eq!(codes[0], 65535);
    assert!(
        (f64::from(codes[1]) - 65535.0 * 0.5081).abs() <= 3.3,
        "{}",
        codes[1]
    );
    assert_eq!((codes[2], codes[3], codes[4]), (0, 65535, 0));
}

#[test]
fn sheets_are_8_bit_srgb() {
    let bytes = srgb_png(1, 2, &[[0, 128, 255], [1, 2, 3]]).unwrap();
    let (info, data) = decode(&bytes);
    assert_eq!(info.bit_depth, BitDepth::Eight);
    assert_eq!(info.srgb, Some(SrgbRenderingIntent::Perceptual));
    assert_eq!(data, [0, 128, 255, 1, 2, 3]);
}

/// 1920 x 1080, three tiles: factor 2 gives 3 x 960 + 8 = 2888 px, 3 gives 1928, 4 gives 1448;
/// 256 x 144 fits at 1 (776 px).
#[test]
fn the_sheet_factor_keeps_the_long_edge_within_1600() {
    assert_eq!(sheet_factor(1920, 1080, 3), 4);
    assert_eq!(sheet_factor(256, 144, 3), 1);
    assert_eq!(sheet_factor(1600, 1601, 1), 2);
}

#[test]
fn the_box_filter_averages_whole_and_partial_blocks() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    let (width, height, out) = downscale(3, 3, &values, 2, mean);
    assert_eq!((width, height), (2, 2));
    assert_eq!(
        out,
        [
            (1.0 + 2.0 + 4.0 + 5.0) / 4.0,
            (3.0 + 6.0) / 2.0,
            (7.0 + 8.0) / 2.0,
            9.0
        ]
    );
}

#[test]
fn tiles_sit_side_by_side_with_grey_gaps() {
    let (width, pixels) = sheet(2, 1, &[vec![[1; 3], [2; 3]], vec![[3; 3], [4; 3]]]);
    assert_eq!(width, 2 + GAP + 2);
    assert_eq!(pixels[0], [1; 3]);
    assert_eq!(pixels[1], [2; 3]);
    assert!(pixels[2..2 + GAP]
        .iter()
        .all(|&pixel| pixel == [GAP_CODE; 3]));
    assert_eq!(pixels[2 + GAP], [3; 3]);
}

/// Grey at 0, the end colours at the scale and beyond, halfway at half the scale.
#[test]
fn differences_use_one_scale() {
    assert_eq!(diff_colour(0.0), DIFF_ZERO);
    assert_eq!(diff_colour(DIFF_SCALE_CODES), DIFF_BRIGHTER);
    assert_eq!(diff_colour(10.0 * DIFF_SCALE_CODES), DIFF_BRIGHTER);
    assert_eq!(diff_colour(-DIFF_SCALE_CODES), DIFF_DARKER);
    assert_eq!(diff_colour(DIFF_SCALE_CODES / 2.0), [179, 124, 64]);
    assert_eq!(delta_codes(100.0, 100.0), 0.0);
    // 4095 x (0.7518 - 0.5081) = 997.9, from the published PQ values.
    assert!((delta_codes(1000.0, 100.0) - 997.9).abs() < 0.5);
    let (info, _) = decode(&legend().unwrap());
    assert_eq!((info.width, info.height), (256, 16));
}

/// The SDR tile goes through the fixed transform before the box filter: two pixels at 0 and the
/// peak average to linear 0.5, not to an average of codes.
#[test]
fn sdr_tiles_average_linear_light() {
    let tile = sdr_tile(2, 1, &[[0.0; 3], [600.0; 3]], 600.0, 2);
    assert_eq!(tile, [[sdr::srgb_code(0.5); 3]]);
    assert_eq!(sdr::srgb_code(0.5), 188);
}
