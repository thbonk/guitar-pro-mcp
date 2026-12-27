//
//   playability.rs
//   guitar_pro_mcp::domain::analysis::playability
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

//! How hard a track is for the fretting hand.

use std::ops::Range;

use guitarpro::analysis::effort::{BeatEffort, TrackEffort, track_effort};
use guitarpro::{Fingering, Note, NoteType, Song};
use serde::Serialize;

use super::super::DomainError;
use super::super::edit::fingering::add_fingering;
use super::super::normal::voices_mut;
use super::super::numbers::TrackIndex;
use super::{PlacedNote, expanded, fretted, ranges, rounded, score, score_track};

/// Measures that are listed as the hardest ones.
const HARDEST: usize = 5;

#[derive(Debug, Serialize)]
pub(crate) struct Playability {
    /// The effort that the hardest tenth of the measures reaches.
    score: f64,
    widest_stretch_frets: u8,
    widest_stretch_mm: f64,
    position_shifts_per_minute: f64,
    string_skips_per_minute: f64,
    /// Share of the fretted chords and notes that need a barre.
    barre_share: f64,
    /// In the busiest measure.
    notes_per_second: f64,
    unplayable_shapes: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) unplayable_measures: Vec<String>,
    /// Hardest first.
    hardest_measures: Vec<HardMeasure>,
}

#[derive(Debug, Serialize)]
struct HardMeasure {
    measure: usize,
    effort: f64,
    notes_per_second: f64,
    widest_stretch_frets: u8,
    widest_shift_frets: u16,
    barres: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unplayable: bool,
}

/// A beat with the fingers for its notes.
#[derive(Debug, Serialize)]
pub(crate) struct FingeredBeat {
    pub(crate) measure: usize,
    beat: usize,
    /// Left out for voice 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<usize>,
    notes: Vec<PlacedNote>,
}

/// Rates a track.
///
/// # Errors
///
/// Fails for a track without a neck.
pub(crate) fn analyze_playability(
    song: &Song,
    track: TrackIndex,
) -> Result<Playability, DomainError> {
    fretted(song, track)?;
    let score = score(song);
    let effort = score_track(&score, track).and_then(|track| track_effort(&score, track));
    let effort = effort
        .ok_or_else(|| DomainError::Invalid(format!("the crate cannot rate track {track}")))?;
    let unplayable = effort.bars.iter().filter(|bar| bar.impossible > 0);
    let drivers = effort.drivers;
    Ok(Playability {
        score: rounded(effort.score),
        widest_stretch_frets: drivers.widest_span_frets,
        widest_stretch_mm: rounded(drivers.widest_span_mm),
        position_shifts_per_minute: rounded(drivers.shifts_per_minute),
        string_skips_per_minute: rounded(drivers.skips_per_minute),
        barre_share: rounded(drivers.barre_share),
        notes_per_second: rounded(drivers.peak_notes_per_second),
        unplayable_shapes: drivers.impossible_shapes,
        unplayable_measures: ranges(unplayable.map(|bar| usize::from(bar.bar.0))),
        hardest_measures: hardest_measures(&effort),
    })
}

/// Suggests fingers for a range of zero-based measures.
///
/// # Errors
///
/// Fails for a track without a neck.
pub(crate) fn suggest_fingers(
    song: &Song,
    track: TrackIndex,
    range: &Range<usize>,
) -> Result<Vec<FingeredBeat>, DomainError> {
    fretted(song, track)?;
    let mut song = expanded(song);
    for beat in voices_mut(&mut song.tracks[track.0]).flat_map(|voice| &mut voice.beats) {
        for note in &mut beat.notes {
            note.effect.left_hand_finger = Fingering::Open;
        }
    }
    add_fingering(&mut song, track, range, true)?;
    let measures = song.tracks[track.0].measures.iter().enumerate();
    let mut beats = Vec::new();
    for (measure, content) in measures.skip(range.start).take(range.len()) {
        for (voice, content) in content.voices.iter().enumerate() {
            for (beat, content) in (1..).zip(&content.beats) {
                let notes = content
                    .notes
                    .iter()
                    .filter(|note| note.kind == NoteType::Normal);
                let notes: Vec<_> = notes.filter_map(placed).collect();
                if !notes.is_empty() {
                    beats.push(FingeredBeat {
                        measure: measure + 1,
                        beat,
                        voice: (voice > 0).then_some(voice + 1),
                        notes,
                    });
                }
            }
        }
    }
    Ok(beats)
}

fn placed(note: &Note) -> Option<PlacedNote> {
    let finger = match note.effect.left_hand_finger {
        Fingering::Index => 1,
        Fingering::Middle => 2,
        Fingering::Annular => 3,
        Fingering::Little => 4,
        _ => 0,
    };
    let string = u8::try_from(note.string).ok()?;
    Some([string, u8::try_from(note.value).ok()?, finger])
}

fn hardest_measures(effort: &TrackEffort) -> Vec<HardMeasure> {
    let mut bars: Vec<_> = effort.bars.iter().filter(|bar| bar.mean > 0.0).collect();
    bars.sort_by(|one, other| other.mean.total_cmp(&one.mean));
    let bars = bars.into_iter().take(HARDEST);
    bars.map(|bar| {
        let beats = || effort.beats.iter().filter(|beat| beat.bar == bar.bar);
        let shift = |beat: &BeatEffort| beat.movement.shift_frets.unsigned_abs();
        HardMeasure {
            measure: usize::from(bar.bar.0) + 1,
            effort: rounded(bar.mean),
            notes_per_second: rounded(if bar.seconds > 0.0 {
                f32::from(bar.attacks) / bar.seconds
            } else {
                0.0
            }),
            widest_stretch_frets: beats()
                .map(|beat| beat.fingering.cost.span_frets)
                .max()
                .unwrap_or(0),
            widest_shift_frets: beats().map(shift).max().unwrap_or(0),
            barres: beats()
                .filter(|beat| !beat.fingering.barres.is_empty())
                .count(),
            unplayable: bar.impossible > 0,
        }
    })
    .collect()
}
