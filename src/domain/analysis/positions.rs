//
//   positions.rs
//   guitar_pro_mcp::domain::analysis::positions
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

//! Other places on the neck for the same notes.

use std::collections::HashMap;
use std::ops::Range;

use guitarpro::analysis::alternatives::{
    Alternative, AlternativeNote, AlternativesError, AlternativesRequest, ChordSpec, FRET_LIMIT,
    Neighbour, TabNote, chord_alternatives,
};
use guitarpro::analysis::chords::identify_chord;
use guitarpro::analysis::positions::{
    Link, MAX_EVENTS, NoteRef, PassageEvent, PassageOption, PassageRequest, PositionKind,
    PositionsError, passage_positions,
};
use guitarpro::{Note, NoteType, SlideType, Song, Track};
use serde::Serialize;

use super::super::DomainError;
use super::super::numbers::{MeasureIndex, TrackIndex};
use super::super::time::{QUARTER, is_grace_beat, measure_ticks};
use super::harmony::{sounding_score, sounding_strings};
use super::{PlacedNote, expanded, fretted, from_other_side, is_zero, rounded, score_track};

/// Other ways to play one beat, easiest first.
#[derive(Debug, Serialize)]
pub(crate) struct BeatPositions {
    /// The name of the chord.
    #[serde(skip_serializing_if = "Option::is_none")]
    chord: Option<String>,
    /// The same pitches on other strings.
    same_notes: Vec<Shape>,
    /// The same chord with other pitches.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    other_voicings: Vec<Shape>,
    /// Harmonics and dead notes, which cannot be moved.
    #[serde(skip_serializing_if = "is_zero")]
    notes_left_out: usize,
}

#[derive(Debug, Serialize)]
struct Shape {
    effort: f64,
    /// Fret of the index finger.
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<u8>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    written: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unplayable: bool,
    notes: Vec<PlacedNote>,
}

/// Paths along the neck for a passage.
#[derive(Debug, Serialize)]
pub(crate) struct PassagePaths {
    /// Measure and beat of each entry in the `notes` of an option.
    beats: Vec<[usize; 2]>,
    pub(crate) options: Vec<Path>,
    /// Harmonics and dead notes, which cannot be moved.
    #[serde(skip_serializing_if = "is_zero")]
    notes_left_out: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct Path {
    /// "best", "written", "open" or "position".
    kind: &'static str,
    /// Fret where the index finger mostly is.
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<u8>,
    /// Average for each beat.
    effort: f64,
    shifts: u16,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    written: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    easiest: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unplayable: bool,
    /// The notes of each beat. Left out if the result would become too long.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) notes: Option<Vec<Vec<PlacedNote>>>,
}

impl PassagePaths {
    /// Leaves out the notes of the last options until the JSON fits into `budget` bytes.
    pub(crate) fn leave_out_long_notes(&mut self, budget: usize) {
        let size = |paths: &Self| serde_json::to_string(paths).map_or(0, |json| json.len());
        for index in (0..self.options.len()).rev() {
            if size(self) <= budget {
                break;
            }
            self.options[index].notes = None;
        }
    }
}

/// Finds other ways to play the beat with this zero-based number.
///
/// # Errors
///
/// Fails for a track without a neck and for a beat without notes that can be moved.
pub(crate) fn positions_of_beat(
    song: &Song,
    track: TrackIndex,
    measure: MeasureIndex,
    voice: usize,
    beat: usize,
) -> Result<BeatPositions, DomainError> {
    let voice_name = format!("measure {measure}, voice {}", voice + 1);
    let content = fretted(song, track)?;
    let sounding = sounding_score(song, track);
    let song = expanded(song);
    let beats = song.tracks[track.0].measures[measure.0].voices.get(voice);
    let count = beats.map_or(0, |voice| voice.beats.len());
    if beat >= count {
        return Err(DomainError::Invalid(if count == 0 {
            format!("{voice_name} has no beats")
        } else {
            format!(
                "{voice_name} has no beat {}; beats 1 to {count} are valid",
                beat + 1
            )
        }));
    }
    let voice_events = events(&song, track, voice);
    let place = (measure.0, beat);
    let at = voice_events
        .iter()
        .position(|event| (event.measure, event.beat) == place);
    let Some(at) = at else {
        return Err(DomainError::Invalid(format!(
            "beat {} of {voice_name} has no notes that can be moved",
            beat + 1
        )));
    };
    let event = &voice_events[at];
    let converted = score_track(&sounding, track)
        .and_then(|track| track.measures.values().nth(measure.0))
        .and_then(|measure| {
            measure
                .voices
                .get(&u8::try_from(voice).ok()?)?
                .beats
                .get(beat)
        });
    let chord = converted.and_then(|beat| identify_chord(beat, &sounding_strings(content)));
    let tuning = tuning(content);
    let pitch_class = |note: &TabNote| {
        let open = tuning
            .get(usize::from(note.string) - 1)
            .copied()
            .unwrap_or(0);
        let pitch = open + content.offset + i32::from(note.fret);
        u8::try_from(pitch.rem_euclid(12)).unwrap_or(0)
    };
    let tones: Vec<_> = event.notes.iter().map(pitch_class).collect();
    let request = AlternativesRequest {
        chord: ChordSpec {
            root: chord.as_ref().map_or(tones[0], |chord| chord.root.0),
            bass: chord
                .as_ref()
                .and_then(|chord| chord.bass)
                .map(|bass| bass.0),
            tones,
            block: chord.is_some(),
        },
        capo: capo(content),
        notes: event.notes.clone(),
        before: neighbour(&voice_events, at.checked_sub(1), event.seconds),
        after: neighbour(&voice_events, Some(at + 1), event.seconds),
        tuning,
    };
    let found = chord_alternatives(&request).map_err(|error| match error {
        AlternativesError::Note { string, fret } => beyond_neck(string, fret, content),
        other => DomainError::Invalid(other.to_string()),
    })?;
    let shapes = |alternatives: Vec<Alternative>| {
        let alternatives = alternatives.into_iter();
        alternatives
            .map(|alternative| shape(&alternative, content))
            .collect()
    };
    Ok(BeatPositions {
        chord: chord.map(|chord| chord.to_string()),
        same_notes: shapes(found.same_notes),
        other_voicings: shapes(found.voicings),
        notes_left_out: event.left_out,
    })
}

/// Finds paths along the neck for a voice in a range of zero-based measures.
///
/// # Errors
///
/// Fails for a track without a neck, and for a range without notes or with too many beats.
pub(crate) fn positions_of_passage(
    song: &Song,
    track: TrackIndex,
    voice: usize,
    range: &Range<usize>,
) -> Result<PassagePaths, DomainError> {
    let content = fretted(song, track)?;
    let song = expanded(song);
    let all = events(&song, track, voice);
    let first = all.partition_point(|event| event.measure < range.start);
    let last = all.partition_point(|event| event.measure < range.end);
    let passage = &all[first..last];
    let Some(start) = passage.first() else {
        return Err(DomainError::Invalid(format!(
            "voice {} has no notes that can be moved in these measures",
            voice + 1
        )));
    };
    if passage.len() > MAX_EVENTS {
        return Err(DomainError::Invalid(format!(
            "the passage has {} beats with notes, but at most {MAX_EVENTS} are possible; use a shorter range",
            passage.len()
        )));
    }
    let end = passage.last().map_or(0.0, |event| event.seconds);
    let request = PassageRequest {
        tuning: tuning(content),
        capo: capo(content),
        events: passage
            .iter()
            .map(|event| PassageEvent {
                notes: event.notes.clone(),
                seconds: event.seconds - start.seconds,
            })
            .collect(),
        links: links(passage),
        before: neighbour(&all, first.checked_sub(1), start.seconds),
        after: neighbour(&all, Some(last), end),
    };
    let found = passage_positions(&request).map_err(|error| match error {
        PositionsError::Note { string, fret } => beyond_neck(string, fret, content),
        other => DomainError::Invalid(other.to_string()),
    })?;
    let options = found.options.iter();
    Ok(PassagePaths {
        beats: passage
            .iter()
            .map(|event| [event.measure + 1, event.beat + 1])
            .collect(),
        options: options.map(|option| path(option, content)).collect(),
        notes_left_out: passage.iter().map(|event| event.left_out).sum(),
    })
}

/// A beat with notes that can be moved.
struct Event {
    measure: usize,
    beat: usize,
    /// From the start of the song, without repeats.
    seconds: f32,
    /// With strings counted from the bottom line, as the crate wants them.
    notes: Vec<TabNote>,
    /// For each note: whether it holds the note before, and whether it leads to the next one.
    bonds: Vec<(bool, bool)>,
    left_out: usize,
}

/// All beats of a voice with notes that can be moved.
fn events(song: &Song, track: TrackIndex, voice: usize) -> Vec<Event> {
    let track = &song.tracks[track.0];
    let mut events: Vec<Event> = Vec::new();
    let mut measure_start = 0.0;
    let mut tempo = i32::from(song.tempo);
    let headers = song.measure_headers.iter().zip(&track.measures);
    for (measure, (header, content)) in headers.enumerate() {
        if header.tempo > 0 {
            tempo = header.tempo;
        }
        let seconds = |ticks: i64| seconds(ticks, tempo);
        let beats = content.voices.get(voice).map(|voice| &voice.beats);
        for (beat, content) in beats.into_iter().flatten().enumerate() {
            if is_grace_beat(content) {
                continue;
            }
            let movable = content
                .notes
                .iter()
                .filter_map(|note| tab_note(note, track));
            let (notes, bonds): (Vec<_>, Vec<_>) = movable.unzip();
            if notes.is_empty() {
                continue;
            }
            let start = measure_start + seconds(content.start.unwrap_or(QUARTER) - QUARTER);
            // In a measure with too many beats, the last ones start after the next measure.
            let earliest = events.last().map_or(0.0, |event| event.seconds);
            events.push(Event {
                measure,
                beat,
                seconds: start.max(earliest),
                left_out: content.notes.len() - notes.len(),
                notes,
                bonds,
            });
        }
        measure_start += seconds(measure_ticks(&header.time_signature));
    }
    events
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a few milliseconds do not matter for the effort"
)]
fn seconds(ticks: i64, tempo: i32) -> f32 {
    let quarters = ticks as f32 / QUARTER as f32;
    quarters * 60.0 / tempo.max(1) as f32
}

fn tab_note(note: &Note, track: &Track) -> Option<(TabNote, (bool, bool))> {
    let is_tied = note.kind == NoteType::Tie;
    if !(is_tied || note.kind == NoteType::Normal) || note.effect.harmonic.is_some() {
        return None;
    }
    let string = u8::try_from(note.string).ok()?;
    if !(1..=track.strings.len()).contains(&usize::from(string)) {
        return None;
    }
    let leads_on = note.effect.hammer
        || note
            .effect
            .slides
            .iter()
            .any(|slide| matches!(slide, SlideType::ShiftSlideTo | SlideType::LegatoSlideTo));
    let place = TabNote {
        string: from_other_side(string, track),
        fret: u8::try_from(note.value).ok()?,
    };
    Some((place, (is_tied, leads_on)))
}

/// Notes that must stay on one string: ties, hammer-ons, pull-offs and slides.
fn links(events: &[Event]) -> Vec<Link> {
    let reference = |event: usize, note: usize| {
        Some(NoteRef {
            event: u16::try_from(event).ok()?,
            note: u16::try_from(note).ok()?,
        })
    };
    let mut links = Vec::new();
    // The last note on each string so far.
    let mut last = HashMap::new();
    for (index, event) in events.iter().enumerate() {
        for (note, (place, (is_tied, _))) in event.notes.iter().zip(&event.bonds).enumerate() {
            let Some(to) = reference(index, note) else {
                continue;
            };
            if let Some((from, leads_on)) = last.get(&place.string)
                && (*is_tied || *leads_on)
            {
                links.push(Link { from: *from, to });
            }
        }
        for (note, (place, (_, leads_on))) in event.notes.iter().zip(&event.bonds).enumerate() {
            if let Some(from) = reference(index, note) {
                last.insert(place.string, (from, *leads_on));
            }
        }
    }
    links
}

/// The beat before or after, whose hand position counts.
fn neighbour(events: &[Event], index: Option<usize>, seconds: f32) -> Option<Neighbour> {
    let event = events.get(index?)?;
    Some(Neighbour {
        notes: event.notes.clone(),
        seconds: (event.seconds - seconds).abs(),
    })
}

/// The open pitches from the bottom line to the top line.
fn tuning(track: &Track) -> Vec<i32> {
    let strings = track.strings.iter().rev();
    strings.map(|&(_, pitch)| i32::from(pitch)).collect()
}

fn capo(track: &Track) -> u8 {
    u8::try_from(track.offset.max(0)).unwrap_or(u8::MAX)
}

fn beyond_neck(string: u8, fret: u8, track: &Track) -> DomainError {
    DomainError::Invalid(format!(
        "fret {fret} on string {} is beyond fret {FRET_LIMIT}, counted with the capo; this analysis ends there",
        from_other_side(string, track)
    ))
}

fn placed(notes: &[AlternativeNote], track: &Track) -> Vec<PlacedNote> {
    let notes = notes.iter();
    notes
        .map(|note| [from_other_side(note.string, track), note.fret, note.finger])
        .collect()
}

fn shape(alternative: &Alternative, track: &Track) -> Shape {
    Shape {
        effort: rounded(alternative.total),
        position: alternative.position,
        written: alternative.written,
        unplayable: alternative.impossible,
        notes: placed(&alternative.notes, track),
    }
}

fn path(option: &PassageOption, track: &Track) -> Path {
    let events = option.events.iter();
    Path {
        kind: match option.kind {
            PositionKind::Best => "best",
            PositionKind::Written => "written",
            PositionKind::Open => "open",
            PositionKind::Position => "position",
        },
        position: option.position,
        effort: rounded(option.effort),
        shifts: option.shifts,
        written: option.written,
        easiest: option.cheapest,
        unplayable: option.impossible,
        notes: Some(events.map(|notes| placed(notes, track)).collect()),
    }
}
