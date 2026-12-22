//! NAL units of a length-prefixed HEVC packet, and the few fields of the parameter sets that
//! `--light` must know (H.265 §7.3).

use std::collections::BTreeMap;

use anyhow::{Context, Result};

pub const VPS: u8 = 32;
pub const SPS: u8 = 33;
pub const PPS: u8 = 34;

#[derive(Clone, Copy, Debug)]
pub struct Nal<'a> {
    pub kind: u8,
    pub layer: u8,
    /// The whole unit with its two header bytes.
    pub data: &'a [u8],
}

impl<'a> Nal<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        let &[first, second, ..] = data else {
            anyhow::bail!("a NAL unit of {} bytes has no header", data.len());
        };
        Ok(Self {
            kind: (first >> 1) & 0x3F,
            layer: ((first & 1) << 5) | (second >> 3),
            data,
        })
    }

    /// The first two bits of the payload; in a slice they are `first_slice_segment_in_pic_flag`
    /// and, for a keyframe, `no_output_of_prior_pics_flag`.
    pub fn leading_bits(&self) -> (bool, bool) {
        let byte = self.data.get(2).copied().unwrap_or(0);
        (byte & 0x80 != 0, byte & 0x40 != 0)
    }
}

/// The NAL units of a packet. A length that does not fit the packet is an error: what follows it
/// is unknown, and a decoder drops the picture.
pub fn split(data: &[u8], length_size: usize) -> Result<Vec<Nal<'_>>> {
    let mut units = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let (prefix, body) = rest
            .split_at_checked(length_size)
            .context("the packet ends inside a NAL unit length")?;
        let length = prefix
            .iter()
            .fold(0usize, |length, &byte| (length << 8) | usize::from(byte));
        let (unit, next) = body
            .split_at_checked(length)
            .context("a NAL unit is longer than its packet")?;
        if !unit.is_empty() {
            units.push(Nal::new(unit)?);
        }
        rest = next;
    }
    Ok(units)
}

/// The NAL units an `hvcC` record carries (ISO/IEC 14496-15 §8.3.2.1.2).
pub fn hvcc_units(record: &[u8]) -> Result<Vec<Nal<'_>>> {
    const TRUNCATED: &str = "the hvcC record is truncated";
    fn take<'a>(rest: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
        let (head, tail) = rest.split_at_checked(count).context(TRUNCATED)?;
        *rest = tail;
        Ok(head)
    }
    fn number(bytes: &[u8]) -> usize {
        usize::from(u16::from_be_bytes([bytes[0], bytes[1]]))
    }
    let mut rest = record.get(22..).context(TRUNCATED)?;
    let arrays = take(&mut rest, 1)?[0];
    let mut units = Vec::new();
    for _ in 0..arrays {
        take(&mut rest, 1)?;
        for _ in 0..number(take(&mut rest, 2)?) {
            let length = number(take(&mut rest, 2)?);
            units.push(Nal::new(take(&mut rest, length)?)?);
        }
    }
    Ok(units)
}

/// Reads the payload of a NAL unit bit by bit, without its emulation prevention bytes.
struct Bits {
    bytes: Vec<u8>,
    position: usize,
}

impl Bits {
    fn of(unit: &Nal<'_>) -> Self {
        let mut bytes = Vec::with_capacity(unit.data.len());
        let mut zeros = 0;
        for &byte in &unit.data[2..] {
            if zeros >= 2 && byte == 3 {
                zeros = 0;
                continue;
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            bytes.push(byte);
        }
        Self { bytes, position: 0 }
    }

    fn read(&mut self, count: usize) -> Result<u32> {
        let mut value = 0;
        for _ in 0..count {
            let byte = self
                .bytes
                .get(self.position / 8)
                .context("a parameter set ends too early")?;
            value = (value << 1) | u32::from(byte >> (7 - self.position % 8) & 1);
            self.position += 1;
        }
        Ok(value)
    }

    fn skip(&mut self, count: usize) {
        self.position += count;
    }

    /// Exp-Golomb `ue(v)`; the identifiers read here are small.
    fn unsigned(&mut self) -> Result<u32> {
        let mut zeros = 0;
        while self.read(1)? == 0 {
            zeros += 1;
            anyhow::ensure!(zeros < 32, "a parameter set holds an invalid number");
        }
        Ok((1u32 << zeros) - 1 + self.read(zeros)?)
    }
}

/// `sps_seq_parameter_set_id`, which follows the profile, tier and level.
fn sps_id(unit: &Nal<'_>) -> Result<u32> {
    let mut bits = Bits::of(unit);
    bits.skip(4);
    let sub_layers = bits.read(3)? as usize;
    bits.skip(1);
    // General profile (88 bits) and level (8 bits), then two presence flags for each lower
    // sub-layer, padded to eight pairs.
    bits.skip(96);
    let mut present = Vec::new();
    for _ in 0..sub_layers {
        present.push((bits.read(1)?, bits.read(1)?));
    }
    if sub_layers > 0 {
        bits.skip(2 * (8 - sub_layers));
    }
    for (profile, level) in present {
        bits.skip(88 * profile as usize + 8 * level as usize);
    }
    bits.unsigned()
}

/// `pps_pic_parameter_set_id` and `output_flag_present_flag`.
fn pps_fields(unit: &Nal<'_>) -> Result<(u32, bool)> {
    let mut bits = Bits::of(unit);
    let id = bits.unsigned()?;
    bits.unsigned()?;
    bits.skip(1);
    Ok((id, bits.read(1)? == 1))
}

/// The parameter sets in force, by NAL type and id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParameterSets(BTreeMap<(u8, u32), Vec<u8>>);

impl ParameterSets {
    /// Takes a VPS, SPS or PPS and ignores every other unit; returns whether the sets changed.
    ///
    /// Two of them end a light run: a PPS that lets a slice suppress its picture's output, and an
    /// SPS that replaces a different one, because a decoder then starts a new sequence format.
    pub fn insert(&mut self, unit: &Nal<'_>) -> Result<bool> {
        if unit.layer != 0 {
            return Ok(false);
        }
        let id = match unit.kind {
            VPS => Bits::of(unit).read(4)?,
            SPS => sps_id(unit)?,
            PPS => {
                let (id, output_flag) = pps_fields(unit)?;
                if output_flag {
                    anyhow::bail!("its pictures can be marked as not for output");
                }
                id
            }
            _ => return Ok(false),
        };
        // Zero bytes after the unit belong to the framing.
        let end = unit.data.iter().rposition(|&byte| byte != 0);
        let bytes = &unit.data[..end.map_or(0, |end| end + 1)];
        let known = self.0.get(&(unit.kind, id));
        if known.is_some_and(|known| known == bytes) {
            return Ok(false);
        }
        if unit.kind == SPS && known.is_some() {
            anyhow::bail!("its sequence parameters change");
        }
        self.0.insert((unit.kind, id), bytes.to_vec());
        Ok(true)
    }

    /// The sets as length-prefixed NAL units, each after the sets it refers to.
    pub fn to_bytes(&self, length_size: usize) -> Vec<u8> {
        self.0
            .values()
            .flat_map(|unit| {
                let length = (unit.len() as u64).to_be_bytes();
                [&length[8 - length_size..], unit.as_slice()].concat()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(kind: u8, payload: &[u8]) -> Vec<u8> {
        [&[kind << 1, 1], payload].concat()
    }

    fn insert(sets: &mut ParameterSets, bytes: &[u8]) -> Result<bool> {
        sets.insert(&Nal::new(bytes).unwrap())
    }

    /// Bits written as text, MSB first and padded with the stop bit pattern of the caller.
    fn bits(text: &str) -> Vec<u8> {
        let digits: Vec<u8> = text.bytes().filter(|byte| *byte != b' ').collect();
        digits
            .chunks(8)
            .map(|chunk| {
                chunk.iter().enumerate().fold(0, |byte, (index, digit)| {
                    byte | (digit - b'0') << (7 - index)
                })
            })
            .collect()
    }

    #[test]
    fn a_packet_splits_into_its_units() {
        let packet = [0, 0, 0, 3, 0x42, 0x01, 9, 0, 0, 0, 2, 0x7E, 0x09];
        let units = split(&packet, 4).unwrap();
        let seen: Vec<_> = units
            .iter()
            .map(|unit| (unit.kind, unit.layer, unit.data.len()))
            .collect();
        assert_eq!(seen, [(SPS, 0, 3), (63, 1, 2)]);
        assert_eq!(split(&[2, 0x42, 1], 1).unwrap().len(), 1);
        assert_eq!(split(&[], 4).unwrap().len(), 0);
    }

    #[test]
    fn a_length_that_does_not_fit_is_an_error() {
        assert!(split(&[0, 0, 0, 4, 0x42, 0x01, 9], 4).is_err());
        assert!(split(&[0, 0, 0, 2, 0x42, 0x01, 0, 0], 4).is_err());
        assert!(split(&[0, 0, 0, 1, 0x42], 4).is_err(), "no header");
    }

    #[test]
    fn the_hvcc_record_lists_its_units() {
        let mut record = vec![0u8; 22];
        record.push(2);
        record.extend([0xA1, 0, 1, 0, 3, 0x42, 0x01, 7]);
        record.extend([0xA2, 0, 2, 0, 2, 0x44, 0x01, 0, 2, 0x44, 0x01]);
        let kinds: Vec<u8> = hvcc_units(&record)
            .unwrap()
            .iter()
            .map(|u| u.kind)
            .collect();
        assert_eq!(kinds, [SPS, PPS, PPS]);
        for length in [10, 22, record.len() - 1] {
            assert!(hvcc_units(&record[..length]).is_err(), "{length} bytes");
        }
    }

    /// The bit positions come from H.265 §7.3.2.2 and §7.3.3: 8 bits, 96 bits of general profile
    /// and level, 16 presence bits when there are sub-layers, then 88 and 8 bits per layer.
    #[test]
    fn the_sps_id_is_found_after_the_sub_layer_profiles() {
        // One layer: id 2 is `011`.
        let plain = [bits("0000 000 1"), vec![0x55; 12], bits("011 1 0000")].concat();
        assert_eq!(sps_id(&Nal::new(&unit(SPS, &plain)).unwrap()).unwrap(), 2);
        // Two lower layers, the first with profile and level, the second with level only.
        let layered = [
            bits("0000 010 1"),
            vec![0x55; 12],
            bits("11 01 00 00 00 00 00 00"),
            vec![0x55; 11 + 1 + 1],
            bits("00101 000"),
        ]
        .concat();
        assert_eq!(sps_id(&Nal::new(&unit(SPS, &layered)).unwrap()).unwrap(), 4);
    }

    #[test]
    fn emulation_prevention_bytes_are_not_payload() {
        // 00 00 03 01: the 03 is dropped, so the 24 bits read 0x000001.
        let bytes = unit(SPS, &[0, 0, 3, 1]);
        assert_eq!(Bits::of(&Nal::new(&bytes).unwrap()).read(24).unwrap(), 1);
    }

    #[test]
    fn a_repeated_set_is_no_change_and_a_new_pps_is_one() {
        let mut sets = ParameterSets::default();
        // PPS id 0 for SPS 0, no dependent slices, no output flag; the rest is arbitrary.
        let pps = unit(PPS, &bits("1 1 0 0 1010"));
        assert!(insert(&mut sets, &pps).unwrap());
        assert!(!insert(&mut sets, &pps).unwrap());
        assert!(!insert(&mut sets, &[pps.as_slice(), &[0, 0]].concat()).unwrap());
        assert!(insert(&mut sets, &unit(PPS, &bits("1 1 0 0 1110"))).unwrap());
        // Another id does not replace it, and a unit of another layer or type is ignored.
        assert!(insert(&mut sets, &unit(PPS, &bits("010 1 0 0 11"))).unwrap());
        assert!(!insert(&mut sets, &[PPS << 1, 0x09, 0xFF]).unwrap());
        assert!(!insert(&mut sets, &unit(39, &[0xFF])).unwrap());
        assert_eq!(
            sets.to_bytes(4),
            [
                [0, 0, 0, 3].as_slice(),
                &unit(PPS, &bits("1 1 0 0 1110")),
                &[0, 0, 0, 3],
                &unit(PPS, &bits("010 1 0 0 11")),
            ]
            .concat()
        );
    }

    #[test]
    fn a_pps_with_the_output_flag_and_a_changed_sps_are_refused() {
        let mut sets = ParameterSets::default();
        let error = insert(&mut sets, &unit(PPS, &bits("1 1 0 1 1010"))).unwrap_err();
        assert!(error.to_string().contains("not for output"), "{error}");

        let sps = |last: &str| {
            unit(
                SPS,
                &[bits("0000 000 1"), vec![0x55; 12], bits(last)].concat(),
            )
        };
        assert!(insert(&mut sets, &sps("1 0000001")).unwrap());
        assert!(!insert(&mut sets, &sps("1 0000001")).unwrap());
        // SPS 1 is another set, not a change of SPS 0.
        assert!(insert(&mut sets, &sps("010 00001")).unwrap());
        let error = insert(&mut sets, &sps("1 0000011")).unwrap_err();
        assert!(error.to_string().contains("parameters change"), "{error}");
    }
}
