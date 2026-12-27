//
//   chords.rs
//   guitar_pro_mcp::domain::edit::chords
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

//! Chord names and diagrams above beats.

use guitarpro::edit::chords::{
    ChordSpec, Shape, build_chord, chord_suffixes, clear_chords, prune_diagrams,
};
use guitarpro::{Beat, BeatStatus, Chord, Song, Track};

use super::super::DomainError;
use super::super::numbers::{MeasureIndex, TrackIndex};

/// The fret of a string that is not played.
const NOT_PLAYED: i8 = -1;
/// Frets that a diagram shows.
const SHOWN_FRETS: i8 = 5;

/// A chord for a beat, or the removal of the one that is there.
#[derive(Debug, Clone)]
pub(crate) struct ChordEdit {
    pub(crate) measure: MeasureIndex,
    /// Zero-based, like `beat`.
    pub(crate) voice: usize,
    pub(crate) beat: usize,
    pub(crate) chord: Option<NewChord>,
}

#[derive(Debug, Clone)]
pub(crate) struct NewChord {
    pub(crate) name: String,
    /// Frets from string 1 on, `None` for strings that are not played.
    pub(crate) diagram: Option<(Vec<Option<i8>>, Option<u8>)>,
}

/// Places and removes chords of a track, after removing all of them if `clear` is set. Returns
/// how many chords were removed.
///
/// # Errors
///
/// Fails if a beat or a chord does not exist, or for percussion.
pub(crate) fn set_chords(
    song: &mut Song,
    track: TrackIndex,
    edits: &[ChordEdit],
    clear: bool,
) -> Result<usize, DomainError> {
    if song.tracks[track.0].percussion_track {
        return Err(DomainError::Invalid(
            "a percussion track cannot have chords".to_owned(),
        ));
    }
    let mut removed = 0;
    if clear {
        removed =
            clear_chords(song, track.0).map_err(|error| DomainError::Invalid(error.to_string()))?;
    }
    let track = &mut song.tracks[track.0];
    for (index, edit) in edits.iter().enumerate() {
        let fail = |reason: String| DomainError::Invalid(format!("chords[{index}]: {reason}"));
        let chord = edit.chord.as_ref().map(|chord| build(chord, track));
        let chord = chord.transpose().map_err(fail)?;
        let beat = find_beat(track, edit).map_err(fail)?;
        let is_removal = chord.is_none();
        let old = std::mem::replace(&mut beat.effect.chord, chord);
        removed += usize::from(is_removal && old.is_some());
    }
    prune_diagrams(track);
    Ok(removed)
}

fn build(chord: &NewChord, track: &Track) -> Result<Chord, String> {
    let spec = ChordSpec::parse(&chord.name).map_err(|_| {
        let types = chord_suffixes().filter(|suffix| !suffix.is_empty());
        format!(
            "\"{}\" is not a chord. After the root such as C or F# comes nothing for major or one of: {}. A bass note can follow, such as C/G",
            chord.name,
            types.collect::<Vec<_>>().join(", ")
        )
    })?;
    let Some((frets, first_fret)) = &chord.diagram else {
        return build_chord(&spec, track, None).map_err(|error| error.to_string());
    };
    if frets.len() != track.strings.len() {
        return Err(format!(
            "the diagram has {} frets, but the track has {} strings",
            frets.len(),
            track.strings.len()
        ));
    }
    let frets: Vec<_> = frets
        .iter()
        .map(|fret| fret.unwrap_or(NOT_PLAYED))
        .collect();
    let shape = Shape {
        first_fret: first_fret.unwrap_or_else(|| usual_first_fret(&frets)),
        frets: frets.clone(),
    };
    let mut chord = build_chord(&spec, track, Some(&shape)).map_err(|error| error.to_string())?;
    // The crate takes the order of the strings from their pitches, which is wrong for a banjo.
    chord.strings = frets;
    Ok(chord)
}

/// Shapes near the nut are shown from the first fret, others from their lowest fret.
fn usual_first_fret(frets: &[i8]) -> u8 {
    let pressed = || frets.iter().copied().filter(|&fret| fret > 0);
    if pressed().max().unwrap_or(0) <= SHOWN_FRETS {
        return 1;
    }
    pressed()
        .min()
        .and_then(|fret| u8::try_from(fret).ok())
        .unwrap_or(1)
}

fn find_beat<'a>(track: &'a mut Track, edit: &ChordEdit) -> Result<&'a mut Beat, String> {
    let measure = &mut track.measures[edit.measure.0];
    if measure.simile_mark.is_some() {
        return Err(format!(
            "measure {} has a simile mark instead of beats; apply_simile_marks can expand it",
            edit.measure
        ));
    }
    let place = format!("measure {}, voice {}", edit.measure, edit.voice + 1);
    let voice = measure.voices.get_mut(edit.voice);
    let beats = voice
        .map(|voice| voice.beats.as_mut_slice())
        .unwrap_or_default();
    let count = beats.len();
    if beats.iter().all(|beat| beat.status == BeatStatus::Empty) {
        return Err(format!("{place} has no beats"));
    }
    beats.get_mut(edit.beat).ok_or_else(|| {
        format!(
            "{place} has no beat {}; beats 1 to {count} are valid",
            edit.beat + 1
        )
    })
}
