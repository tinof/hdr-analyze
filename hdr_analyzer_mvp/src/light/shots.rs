//! The studio's shots, closed one after the other while the file is read.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;

use super::rpu::StudioData;

/// H.265 §A.4.2 limits a decoder to 16 stored pictures, so at most 15 pictures can precede a
/// picture in the stream and follow it on screen. Once this many pictures at or after a time are
/// read, no earlier picture can still come.
const PICTURES_THAT_CLOSE: usize = 16;

/// A studio can blend its values into the next shot, which changes them with every picture and
/// sets no flag. Such a shot is decoded in full. In a film that does so all the time that would
/// be most of the work of a full measurement without a GPU: more than one picture in this many
/// is too much, once there are [`FEW_PICTURES`] of them (about 10 minutes of decoding).
const BLENDED_SHARE: usize = 10;
const FEW_PICTURES: usize = 5_000;

/// A picture a decoder outputs.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub pts: i64,
    /// Its video packet, counted in decode order.
    pub packet: usize,
    pub keyframe: bool,
    pub studio: StudioData,
}

/// Collects pictures in decode order and hands out complete shots in presentation order.
#[derive(Debug, Default)]
pub struct ShotList {
    /// Pictures of shots that are still open, by pts.
    open: BTreeMap<i64, Picture>,
    /// Those of them that start a shot.
    starts: BTreeSet<i64>,
    /// The start of the first shot that is not closed.
    closed_before: Option<i64>,
    /// Frames of the closed shots.
    closed_frames: usize,
    /// Those of them in shots whose L1 changes.
    blended_frames: usize,
}

/// A complete shot: every picture from one start to the next, in presentation order.
#[derive(Debug)]
pub struct Shot {
    /// The first frame, counted from the first frame a decoder outputs.
    pub start: usize,
    pub pictures: Vec<Picture>,
}

impl Shot {
    /// The studio's L1 average, or `None` when its L1 changes inside the shot.
    pub fn studio_avg(&self) -> Option<u16> {
        let l1 = self.pictures[0].studio.l1;
        let steady = self.pictures.iter().all(|picture| picture.studio.l1 == l1);
        steady.then_some(l1[1])
    }
}

impl ShotList {
    pub fn push(&mut self, picture: Picture) -> Result<()> {
        if self.closed_before.is_some_and(|start| picture.pts < start) {
            anyhow::bail!(
                "the picture with pts {} comes later in the stream than HEVC allows",
                picture.pts
            );
        }
        if picture.studio.starts_shot {
            self.starts.insert(picture.pts);
        }
        self.open.insert(picture.pts, picture);
        Ok(())
    }

    /// The next shot, once no picture of it can still come; at the `end` of the stream every
    /// shot is complete.
    pub fn next_complete(&mut self, end: bool) -> Result<Option<Shot>> {
        let Some((&first, _)) = self.open.first_key_value() else {
            return Ok(None);
        };
        // The first frame of the video starts a shot with or without a flag.
        let next_start = self.starts.range(first + 1..).next().copied();
        let complete = end
            || next_start.is_some_and(|start| {
                self.open.range(start..).take(PICTURES_THAT_CLOSE).count() == PICTURES_THAT_CLOSE
            });
        if !complete {
            return Ok(None);
        }
        let rest = next_start.map_or_else(BTreeMap::new, |start| self.open.split_off(&start));
        let pictures: Vec<Picture> = std::mem::replace(&mut self.open, rest)
            .into_values()
            .collect();
        self.starts.remove(&first);
        self.closed_before = next_start.or(self.closed_before);
        let start = self.closed_frames;
        self.closed_frames += pictures.len();
        let shot = Shot { start, pictures };
        if shot.studio_avg().is_none() {
            self.blended_frames += shot.pictures.len();
            if self.blended_frames > FEW_PICTURES
                && self.blended_frames * BLENDED_SHARE > self.closed_frames
            {
                anyhow::bail!(
                    "the studio's L1 changes inside shots with {} of the first {} pictures",
                    self.blended_frames,
                    self.closed_frames
                );
            }
        }
        Ok(Some(shot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(pts: i64, starts_shot: bool, average: u16) -> Picture {
        Picture {
            pts,
            packet: 0,
            keyframe: false,
            studio: StudioData {
                l1: [0, average, 3000],
                anchor: 1000,
                starts_shot,
            },
        }
    }

    fn times(shot: Option<Shot>) -> Option<(usize, Vec<i64>)> {
        shot.map(|shot| (shot.start, shot.pictures.iter().map(|p| p.pts).collect()))
    }

    /// 15 pictures from the new shot can precede the last picture of the old one; the 16th
    /// proves that the old shot is complete.
    #[test]
    fn a_shot_closes_with_the_sixteenth_picture_after_it() {
        let mut list = ShotList::default();
        for pts in [0, 10, 20] {
            list.push(picture(pts, false, 500)).unwrap();
        }
        list.push(picture(40, true, 700)).unwrap();
        for pts in 1..15 {
            list.push(picture(40 + pts, false, 700)).unwrap();
        }
        assert!(list.next_complete(false).unwrap().is_none(), "15 pictures");
        // The latest picture HEVC allows.
        list.push(picture(30, false, 500)).unwrap();
        assert!(list.next_complete(false).unwrap().is_none());
        list.push(picture(55, false, 700)).unwrap();
        assert_eq!(
            times(list.next_complete(false).unwrap()),
            Some((0, vec![0, 10, 20, 30]))
        );
        assert!(list.next_complete(false).unwrap().is_none());

        let error = list.push(picture(39, false, 500)).unwrap_err();
        assert!(error.to_string().contains("later in the stream"), "{error}");
        // At its start or after it, a picture still belongs to the open shot.
        list.push(picture(56, false, 700)).unwrap();
        let rest = times(list.next_complete(true).unwrap()).unwrap();
        assert_eq!((rest.0, rest.1.len(), rest.1[0]), (4, 17, 40));
        assert!(list.next_complete(true).unwrap().is_none());
    }

    /// The leading pictures of a keyframe that starts a shot arrive after it and belong to the
    /// shot before it.
    #[test]
    fn leading_pictures_join_the_shot_before_their_keyframe() {
        let mut list = ShotList::default();
        for (pts, start) in [(0, true), (1, false), (4, true), (2, false), (3, false)] {
            list.push(picture(pts, start, if pts < 4 { 500 } else { 700 }))
                .unwrap();
        }
        let first = times(list.next_complete(true).unwrap());
        assert_eq!(first, Some((0, vec![0, 1, 2, 3])));
        assert_eq!(times(list.next_complete(true).unwrap()), Some((4, vec![4])));
    }

    #[test]
    fn a_later_start_can_still_split_an_open_shot() {
        let mut list = ShotList::default();
        list.push(picture(0, true, 500)).unwrap();
        list.push(picture(8, true, 700)).unwrap();
        list.push(picture(4, true, 600)).unwrap();
        let shots: Vec<_> =
            std::iter::from_fn(|| times(list.next_complete(true).unwrap())).collect();
        assert_eq!(shots, [(0, vec![0]), (1, vec![4]), (2, vec![8])]);
    }

    #[test]
    fn a_shot_whose_l1_changes_inside_has_no_average_of_its_own() {
        let mut list = ShotList::default();
        for (pts, start, average) in [(0, true, 500), (1, false, 500), (2, true, 700)] {
            list.push(picture(pts, start, average)).unwrap();
        }
        list.push(picture(3, false, 701)).unwrap();
        let averages: Vec<_> = std::iter::from_fn(|| {
            list.next_complete(true)
                .unwrap()
                .map(|shot| shot.studio_avg())
        })
        .collect();
        assert_eq!(averages, [Some(500), None]);
    }

    /// Shots of 100 pictures, of which every `blended`th changes its L1: the first picture count
    /// at which the film is refused, within 60,000.
    fn refused_at(blended: usize) -> Option<String> {
        let mut list = ShotList::default();
        for shot in 0..600 {
            for frame in 0..100 {
                let average = 500 + u16::from(shot % blended == 0 && frame == 99);
                let pts = shot as i64 * 100 + frame;
                list.push(picture(pts, frame == 0, average)).unwrap();
            }
            while let Some(result) = list.next_complete(false).transpose() {
                if let Err(error) = result {
                    return Some(error.to_string());
                }
            }
        }
        None
    }

    #[test]
    fn a_film_that_blends_a_few_shots_is_measured_and_one_that_always_does_is_refused() {
        assert_eq!(refused_at(11), None);
        // 5,000 pictures are few, whatever their share.
        let always = "changes inside shots with 5100 of the first 5100 pictures";
        assert!(refused_at(1).unwrap().ends_with(always));
        let often = "changes inside shots with 5100 of the first 25100 pictures";
        assert!(refused_at(5).unwrap().ends_with(often));
    }
}
