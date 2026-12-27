//
//   fingering.rs
//   guitar_pro_mcp::domain::edit::fingering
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

//! Fingers of the fretting hand.

use std::ops::Range;

use guitarpro::analysis::fingering::{StringOrder, suggest_fingering};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::{Fingering, NoteType, Song};

use super::super::numbers::TrackIndex;
use super::super::time::QUARTER;
use super::super::{DomainError, similes};

/// Rounding of tuplets moves the start of a beat by less than this many ticks.
const TOLERANCE: i64 = 5;

/// Writes suggested fingers into a range of zero-based measures and returns how many notes
/// changed. Fingers that are there already stay unless `replace` is set.
///
/// # Errors
///
/// Fails for percussion.
pub(crate) fn add_fingering(
    song: &mut Song,
    track: TrackIndex,
    range: &Range<usize>,
    replace: bool,
) -> Result<usize, DomainError> {
    if song.tracks[track.0].percussion_track {
        return Err(DomainError::Invalid(
            "fingering needs a fretted instrument; this is a percussion track".to_owned(),
        ));
    }
    // The hand position depends on what is played before and after, also under simile marks.
    let mut played = song.clone();
    similes::expand(&mut played.tracks[track.0]);
    let score = legacy_song_to_loaded_score(&played).score;
    let track = &mut song.tracks[track.0];
    let order = StringOrder::FromHighest {
        count: u8::try_from(track.strings.len()).unwrap_or(u8::MAX),
    };
    let Some(converted) = score
        .tracks
        .iter()
        .find(|other| usize::from(other.id.0) == track.measures[0].track_index)
    else {
        return Ok(0);
    };
    let measures: Vec<_> = converted.measures.values().collect();
    let suggestions = suggest_fingering(&measures, &score.timeline, order);
    let mut changed = 0;
    let measures = track.measures.iter_mut().zip(&suggestions);
    for (measure, suggestions) in measures.skip(range.start).take(range.len()) {
        for beat in measure.voices.iter_mut().flat_map(|voice| &mut voice.beats) {
            let onset = beat.start.unwrap_or(QUARTER) - QUARTER;
            for note in &mut beat.notes {
                let mut suggestions = suggestions.iter();
                let suggestion = suggestions.find(|suggestion| {
                    (suggestion.string, suggestion.fret) == (note.string, note.value)
                        && (i64::from(suggestion.onset) - onset).abs() < TOLERANCE
                });
                let finger = match suggestion.map(|suggestion| suggestion.finger) {
                    Some(1) => Fingering::Index,
                    Some(2) => Fingering::Middle,
                    Some(3) => Fingering::Annular,
                    Some(4) => Fingering::Little,
                    _ => continue,
                };
                let old = &mut note.effect.left_hand_finger;
                let is_free = replace || matches!(old, Fingering::Open);
                if is_free && note.kind != NoteType::Tie && *old != finger {
                    *old = finger;
                    changed += 1;
                }
            }
        }
    }
    Ok(changed)
}
