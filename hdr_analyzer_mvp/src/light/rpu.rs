//! What the studio wrote about a picture: the L1, L4 and shot flag of its Dolby Vision RPU.

use anyhow::{Context, Result};
use dolby_vision::rpu::dovi_rpu::DoviRpu;
use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StudioData {
    /// L1 minimum, average and maximum, 12-bit PQ.
    pub l1: [u16; 3],
    /// L4 anchor, 12-bit PQ: the studio's per-frame brightness, smoothed over time.
    pub anchor: u16,
    /// `scene_refresh_flag`: the picture starts a shot.
    pub starts_shot: bool,
}

/// Reads the RPU NAL units of one access unit. An error is the reason why `--light` cannot use
/// the picture.
pub fn read(rpus: &[&[u8]]) -> Result<StudioData> {
    let rpu = match rpus {
        [] => anyhow::bail!("has no Dolby Vision RPU"),
        [rpu] => DoviRpu::parse_unspec62_nalu(rpu)
            .map_err(|error| anyhow::anyhow!("has an unreadable Dolby Vision RPU ({error:#})"))?,
        many => anyhow::bail!("has {} Dolby Vision RPUs", many.len()),
    };
    if rpu.dovi_profile == 5 {
        anyhow::bail!("is Dolby Vision Profile 5, whose video is not PQ YCbCr");
    }
    let metadata = rpu
        .vdr_dm_data
        .as_ref()
        .context("has a Dolby Vision RPU without display metadata")?;
    if metadata.cmv40_metadata.is_some() {
        anyhow::bail!("has CM v4.0 metadata; --light reads CM v2.9");
    }
    let Some(ExtMetadataBlock::Level1(l1)) = metadata.get_block(1) else {
        anyhow::bail!("has no L1 metadata");
    };
    let Some(ExtMetadataBlock::Level4(l4)) = metadata.get_block(4) else {
        anyhow::bail!("has no L4 metadata");
    };
    Ok(StudioData {
        l1: [l1.min_pq, l1.avg_pq, l1.max_pq],
        anchor: l4.anchor_pq,
        starts_shot: metadata.scene_refresh_flag != 0,
    })
}

#[cfg(test)]
mod tests {
    use dolby_vision::rpu::extension_metadata::blocks::{
        ExtMetadataBlockLevel1, ExtMetadataBlockLevel4,
    };
    use dolby_vision::rpu::generate::{GenerateConfig, GenerateProfile, VideoShot};
    use dolby_vision::rpu::vdr_dm_data::CmVersion;

    use super::*;

    fn l1() -> ExtMetadataBlock {
        ExtMetadataBlock::Level1(ExtMetadataBlockLevel1 {
            min_pq: 7,
            max_pq: 2900,
            avg_pq: 1234,
        })
    }

    fn l4() -> ExtMetadataBlock {
        ExtMetadataBlock::Level4(ExtMetadataBlockLevel4 {
            anchor_pq: 987,
            anchor_power: 300,
        })
    }

    /// The NAL units of a shot of two frames with these blocks.
    fn units(
        cm_version: CmVersion,
        profile: GenerateProfile,
        blocks: Vec<ExtMetadataBlock>,
    ) -> Vec<Vec<u8>> {
        let config = GenerateConfig {
            cm_version,
            profile,
            length: 2,
            shots: vec![VideoShot {
                duration: 2,
                metadata_blocks: blocks,
                ..Default::default()
            }],
            ..Default::default()
        };
        config
            .generate_rpu_list()
            .unwrap()
            .iter()
            .map(|rpu| rpu.write_hevc_unspec62_nalu().unwrap())
            .collect()
    }

    fn v29(blocks: Vec<ExtMetadataBlock>) -> Vec<Vec<u8>> {
        units(CmVersion::V29, GenerateProfile::Profile81, blocks)
    }

    #[test]
    fn a_v29_rpu_gives_its_l1_l4_and_shot_flag() {
        let units = v29(vec![l1(), l4()]);
        let expected = StudioData {
            l1: [7, 1234, 2900],
            anchor: 987,
            starts_shot: true,
        };
        assert_eq!(read(&[&units[0]]).unwrap(), expected);
        assert_eq!(
            read(&[&units[1]]).unwrap(),
            StudioData {
                starts_shot: false,
                ..expected
            }
        );
    }

    #[test]
    fn a_picture_it_cannot_use_says_why() {
        let good = v29(vec![l1(), l4()]);
        let mut damaged = good[0].clone();
        let middle = damaged.len() / 2;
        damaged[middle] ^= 0x10;
        let v40 = units(CmVersion::V40, GenerateProfile::Profile81, vec![l1(), l4()]);
        let profile5 = units(CmVersion::V29, GenerateProfile::Profile5, vec![l1(), l4()]);
        let (no_l1, no_l4) = (v29(vec![l4()]), v29(vec![l1()]));
        for (rpus, reason) in [
            (vec![], "no Dolby Vision RPU"),
            (vec![good[0].as_slice(), &good[1]], "2 Dolby Vision RPUs"),
            (vec![damaged.as_slice()], "unreadable"),
            (vec![&v40[0]], "CM v4.0"),
            (vec![&profile5[0]], "Profile 5"),
            (vec![&no_l1[0]], "no L1"),
            (vec![&no_l4[0]], "no L4"),
        ] {
            let error = read(&rpus).unwrap_err().to_string();
            assert!(error.contains(reason), "{error} should name {reason}");
        }
    }
}
