//
//   similes.rs
//   guitar_pro_mcp::domain::similes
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

//! Simile marks: signs that say to repeat the previous one or two measures.

use guitarpro::Track;

pub(crate) const SINGLE: &str = "Simple";
pub(crate) const FIRST_OF_TWO: &str = "FirstOfDouble";
pub(crate) const SECOND_OF_TWO: &str = "SecondOfDouble";

/// How many measures before a mark the measure is that it repeats.
pub(crate) fn distance(mark: &str) -> usize {
    match mark {
        FIRST_OF_TWO | SECOND_OF_TWO => 2,
        _ => 1,
    }
}

/// The measure with the other half of a mark that repeats two measures.
pub(crate) fn other_half(track: &Track, bar: usize) -> Option<usize> {
    let mark = |bar: usize| track.measures.get(bar)?.simile_mark.as_deref();
    let (other, expected) = match mark(bar)? {
        FIRST_OF_TWO => (bar + 1, SECOND_OF_TWO),
        SECOND_OF_TWO => (bar.checked_sub(1)?, FIRST_OF_TWO),
        _ => return None,
    };
    (mark(other) == Some(expected)).then_some(other)
}

/// Replaces simile marks by the notes they stand for and returns the zero-based measures.
pub(crate) fn expand(track: &mut Track) -> Vec<usize> {
    let mut expanded = Vec::new();
    for bar in 0..track.measures.len() {
        let Some(mark) = track.measures[bar].simile_mark.take() else {
            continue;
        };
        expanded.push(bar);
        if let Some(model) = bar.checked_sub(distance(&mark)) {
            let mut voices = track.measures[model].voices.clone();
            for beat in voices.iter_mut().flat_map(|voice| &mut voice.beats) {
                beat.lyrics.clear();
            }
            track.measures[bar].voices = voices;
        }
    }
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs;

    #[test]
    fn replaces_marks_by_notes() {
        let mut song = test_songs::simile_marks();
        song.tracks[0].measures[0].voices[0].beats[0].lyrics = vec!["la".to_owned()];
        let track = &mut song.tracks[0];
        assert_eq!(expand(track), [1, 2, 5, 6]);
        let melody = |track: &Track, bar: usize| -> Vec<i16> {
            let beats = track.measures[bar].voices[0].beats.iter();
            beats.map(|beat| beat.notes[0].value).collect()
        };
        for (bar, model) in [(1, 0), (2, 0), (5, 3), (6, 4)] {
            assert_eq!(melody(track, bar), melody(track, model), "{bar}");
            assert_eq!(track.measures[bar].simile_mark, None);
        }
        assert!(
            track.measures[1].voices[0].beats[0].lyrics.is_empty(),
            "the words are not repeated"
        );
        assert!(expand(track).is_empty());
    }
}
