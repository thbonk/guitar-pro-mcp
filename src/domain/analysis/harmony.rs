//
//   harmony.rs
//   guitar_pro_mcp::domain::analysis::harmony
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

//! Chords, keys and scales.

use std::ops::Range;

use guitarpro::analysis::chords::identify_chord;
use guitarpro::analysis::scales::{KeyGuess, Scale, detect_key_changes, guess_key};
use guitarpro::model::optimized::global::Score;
use guitarpro::{KeySignature, NoteType, Song, Track};
use serde::Serialize;

use super::super::DomainError;
use super::super::names::key_name;
use super::super::normal::voices_mut;
use super::super::numbers::TrackIndex;
use super::{rounded, score};

/// Keys that are listed.
const KEYS: usize = 5;

#[derive(Debug, Default, Serialize)]
pub(crate) struct Harmony {
    /// The most likely keys and scales, best first.
    pub(crate) keys: Vec<Key>,
    pub(crate) key_changes: Vec<KeyStart>,
    pub(crate) chords: Vec<SoundingChord>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Key {
    name: String,
    /// Share of the notes, by length, that belong to the scale.
    coverage: f64,
    /// Share of the different pitches that belong to the scale.
    purity: f64,
}

#[derive(Debug, Serialize)]
pub(crate) struct KeyStart {
    measure: usize,
    /// The major and the minor key with this signature.
    keys: [String; 2],
}

#[derive(Debug, Serialize)]
pub(crate) struct SoundingChord {
    pub(crate) measure: usize,
    beat: usize,
    /// Left out for voice 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<usize>,
    pub(crate) name: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    uncertain: bool,
}

/// Names the chords and keys in a range of zero-based measures. A chord that is struck again in
/// the same measure is listed once.
///
/// # Errors
///
/// Fails for percussion.
pub(crate) fn analyze_harmony(
    song: &Song,
    track: TrackIndex,
    range: &Range<usize>,
) -> Result<Harmony, DomainError> {
    if song.tracks[track.0].percussion_track {
        return Err(DomainError::Invalid(format!(
            "harmony needs pitched notes, but track {track} is a percussion track"
        )));
    }
    let mut score = sounding_score(song, track);
    let strings = sounding_strings(&song.tracks[track.0]);
    let Some(track) = score.tracks.get_mut(track.0) else {
        return Ok(Harmony::default());
    };
    track
        .measures
        .retain(|measure, _| range.contains(&usize::from(measure.0)));
    let mut beats = Vec::new();
    let mut chords: Vec<SoundingChord> = Vec::new();
    for (measure, content) in &track.measures {
        let measure = usize::from(measure.0) + 1;
        let mut voices: Vec<_> = content.voices.iter().collect();
        voices.sort_by_key(|(voice, _)| **voice);
        for (voice, content) in voices {
            let voice = (*voice > 0).then_some(usize::from(*voice) + 1);
            for (beat, content) in (1..).zip(&content.beats) {
                beats.push(content);
                let Some(chord) = identify_chord(content, &strings) else {
                    continue;
                };
                let name = chord.to_string();
                let is_known = chords.last().is_some_and(|last| {
                    (last.measure, last.voice, &last.name) == (measure, voice, &name)
                });
                if !is_known {
                    chords.push(SoundingChord {
                        measure,
                        beat,
                        voice,
                        name,
                        uncertain: chord.uncertain,
                    });
                }
            }
        }
    }
    let changes = detect_key_changes(track, &strings).into_iter();
    Ok(Harmony {
        keys: likely_keys(guess_key(&beats, &strings)),
        key_changes: changes
            .map(|change| KeyStart {
                measure: range.start + change.at_measure + 1,
                keys: [false, true].map(|is_minor| {
                    key_name(&KeySignature {
                        is_minor,
                        ..change.key
                    })
                }),
            })
            .collect(),
        chords,
    })
}

/// A score without dead notes, which have no pitch.
pub(super) fn sounding_score(song: &Song, track: TrackIndex) -> Score {
    let mut song = song.clone();
    for beat in voices_mut(&mut song.tracks[track.0]).flat_map(|voice| &mut voice.beats) {
        beat.notes.retain(|note| note.kind != NoteType::Dead);
    }
    score(&song)
}

/// The strings with their open pitches, raised by the capo.
pub(super) fn sounding_strings(track: &Track) -> Vec<(i8, i8)> {
    let capo = i8::try_from(track.offset).unwrap_or(0);
    let strings = track.strings.iter();
    strings
        .map(|&(string, pitch)| (string, pitch.saturating_add(capo)))
        .collect()
}

/// The best keys. Those that suit the notes equally well start with major and minor.
fn likely_keys(mut guesses: Vec<KeyGuess>) -> Vec<Key> {
    let equal = |one: &KeyGuess, other: &KeyGuess| {
        scale(one.scale).1 == scale(other.scale).1
            && (one.coverage - other.coverage).abs() < f32::EPSILON
            && (one.purity - other.purity).abs() < f32::EPSILON
    };
    for group in guesses.chunk_by_mut(equal) {
        group.sort_by_key(|guess| !matches!(guess.scale, Scale::Major | Scale::NaturalMinor));
    }
    let best = guesses.into_iter().take(KEYS);
    best.map(|guess| Key {
        name: scale_name(&guess),
        coverage: rounded(guess.coverage),
        purity: rounded(guess.purity),
    })
    .collect()
}

/// Name, number of notes, and how many semitones the major scale with the same signature is above
/// the root.
fn scale(scale: Scale) -> (&'static str, u8, u8) {
    match scale {
        Scale::Major => ("major", 7, 0),
        Scale::NaturalMinor => ("minor", 7, 3),
        Scale::HarmonicMinor => ("harmonic minor", 7, 3),
        Scale::MelodicMinor => ("melodic minor", 7, 3),
        Scale::PentatonicMajor => ("major pentatonic", 5, 0),
        Scale::PentatonicMinor => ("minor pentatonic", 5, 3),
        Scale::Blues => ("blues", 6, 3),
        Scale::Dorian => ("dorian", 7, 10),
        Scale::Phrygian => ("phrygian", 7, 8),
        Scale::Lydian => ("lydian", 7, 7),
        Scale::Mixolydian => ("mixolydian", 7, 5),
        Scale::Locrian => ("locrian", 7, 1),
        Scale::WholeTone => ("whole tone", 6, 0),
        Scale::Diminished => ("diminished", 8, 0),
    }
}

fn scale_name(guess: &KeyGuess) -> String {
    let (name, _, to_major) = scale(guess.scale);
    let has_flats = matches!((guess.root.0 + to_major) % 12, 1 | 3 | 5 | 8 | 10);
    let root = if has_flats {
        guess.root.name_flat()
    } else {
        guess.root.name_sharp()
    };
    format!("{root} {name}")
}
