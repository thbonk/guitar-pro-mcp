//
//   mod.rs
//   guitar_pro_mcp::domain::analysis
//
//   Created by Thomas Bonk on 2026-12-27.
//   Copyright 2026 Thomas Bonk <thomas@meandmymac.de>
//
//   Licensed under the Apache License, Version 2.0 (the "License");
//   you may not use this file except in compliance with the License.
//   You may obtain a copy of the License at
//
//       http://www.apache.org/licenses/LICENSE-2.0
//
//   Unless required by applicable law or agreed to in writing, software
//   distributed under the License is distributed on an "AS IS" BASIS,
//   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//   See the License for the specific language governing permissions and
//   limitations under the License.
//

//! Analyses of a song. They work on a copy with written-out simile marks and change nothing.

pub(crate) mod comparison;
pub(crate) mod harmony;
pub(crate) mod playability;
pub(crate) mod positions;
pub(crate) mod structure;

use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::model::optimized::global::{InstrumentKind, Score, StringOrder, TrackId};
use guitarpro::model::optimized::track::Track as ScoreTrack;
use guitarpro::{Song, Track};

use super::numbers::TrackIndex;
use super::{DomainError, similes};

/// A note on the neck: string (1 is the top line), fret (0 is open) and finger of the fretting hand
/// from 1 for the index to 4 for the little finger, or 0 for none.
pub(crate) type PlacedNote = [u8; 3];

/// Writes out the simile marks of all tracks.
fn expanded(song: &Song) -> Song {
    let mut song = song.clone();
    for track in &mut song.tracks {
        similes::expand(track);
    }
    song
}

/// The model of the crate for analyses and exports.
pub(crate) fn score(song: &Song) -> Score {
    let mut score = legacy_song_to_loaded_score(&expanded(song)).score;
    for instrument in &mut score.instruments {
        let order = instrument.kind.string_order();
        if let InstrumentKind::Stringed { tuning, .. } = &mut instrument.kind
            && order == StringOrder::FromLowest
        {
            // The crate takes the order of the strings from the first and the last one, which is
            // wrong for a banjo. It uses the tuning for nothing else but the size of the neck.
            tuning.sort_by_key(|pitch| std::cmp::Reverse(pitch.midi()));
        }
    }
    score
}

fn score_track(score: &Score, track: TrackIndex) -> Option<&ScoreTrack> {
    let id = TrackId(u8::try_from(track.0).ok()?);
    score.tracks.iter().find(|track| track.id == id)
}

/// The track, if it has a neck.
fn fretted(song: &Song, track: TrackIndex) -> Result<&Track, DomainError> {
    let found = &song.tracks[track.0];
    if found.percussion_track || found.strings.is_empty() {
        let reason = if found.percussion_track {
            "is a percussion track"
        } else {
            "has no tablature"
        };
        return Err(DomainError::Invalid(format!(
            "this analysis needs a fretted instrument, but track {track} {reason}"
        )));
    }
    Ok(found)
}

/// The number of a string counted from the other side.
fn from_other_side(string: u8, track: &Track) -> u8 {
    u8::try_from(track.strings.len() + 1)
        .unwrap_or(u8::MAX)
        .saturating_sub(string)
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// Rounds for the client, who needs no more than two decimals.
fn rounded(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// Ascending zero-based measures as ranges of measure numbers such as `3` and `5-8`.
fn ranges(measures: impl IntoIterator<Item = usize>) -> Vec<String> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for measure in measures {
        match ranges.last_mut() {
            Some((_, last)) if *last + 1 == measure => *last = measure,
            _ => ranges.push((measure, measure)),
        }
    }
    ranges.into_iter().map(range_name).collect()
}

fn range_name((first, last): (usize, usize)) -> String {
    if first == last {
        format!("{}", first + 1)
    } else {
        format!("{}-{}", first + 1, last + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs;

    #[test]
    fn a_score_has_the_string_order_of_the_song() {
        let banjo = [62, 59, 55, 50, 67];
        let bars = vec![vec![test_songs::frets(4, &[(5, 0), (1, 2)])]];
        let tracks = vec![test_songs::track("Banjo", &banjo, 105, bars)];
        let song = test_songs::song("Banjo", vec![test_songs::header(4, 4)], tracks);
        let score = score(&song);
        let order = score.instruments[0].kind.string_order();
        assert_eq!(order, StringOrder::FromHighest { count: 5 });
    }

    #[test]
    fn a_score_has_the_beats_of_the_song() {
        for song in test_songs::all() {
            let score = score(&song);
            let song = expanded(&song);
            for (index, track) in song.tracks.iter().enumerate() {
                let converted = score_track(&score, TrackIndex(index)).unwrap();
                for (measure, converted) in track.measures.iter().zip(converted.measures.values()) {
                    for (voice, beats) in (0..).zip(&measure.voices) {
                        assert_eq!(converted.voices[&voice].beats.len(), beats.beats.len());
                    }
                }
            }
        }
    }

    #[test]
    fn names_ranges() {
        assert_eq!(ranges([0, 1, 2, 4, 6, 7]), ["1-3", "5", "7-8"]);
        assert!(ranges([]).is_empty());
    }
}
