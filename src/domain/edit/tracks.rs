//
//   tracks.rs
//   guitar_pro_mcp::domain::edit::tracks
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

//! Properties, number and order of tracks.

use std::collections::BTreeSet;

use guitarpro::audio::midi::MidiChannel;
use guitarpro::edit::merge_tracks::{
    MergeError, MergeOutcome, MergePlan, MergeRequest, merge_tracks, plan_merge,
};
use guitarpro::edit::tracks::{TrackEditError, remove_tracks, reorder_tracks};
use guitarpro::{Note, NoteType, Song, Track};

use super::super::create::{MAX_FRETS, check_range, check_tuning};
use super::super::names::Instrument;
use super::super::normal::{free_channel, voices_mut};
use super::super::numbers::{MeasureIndex, TrackIndex};
use super::super::{DomainError, similes};

/// Changes the instrument of a track. The note says which other tracks changed as well.
///
/// # Errors
///
/// Fails if a percussion track would become a track with strings or the other way round.
pub(crate) fn set_instrument(
    song: &mut Song,
    track: TrackIndex,
    instrument: Instrument,
) -> Result<Option<String>, DomainError> {
    let percussion = song.tracks[track.0].percussion_track;
    let program = match instrument {
        Instrument::Percussion if percussion => return Ok(None),
        Instrument::Program(program) if !percussion => i32::from(program),
        _ => {
            return Err(invalid(
                "a percussion track cannot become a track with strings or the other way round; add a new track instead",
            ));
        }
    };
    let (channel, note) = own_channel(song, track);
    channel.instrument = program;
    song.tracks[track.0].midi_program_gpif = Some(program);
    Ok(note)
}

/// Changes the open strings, from string 1 on. Returns notes about strings that sound different.
///
/// # Errors
///
/// Fails for percussion, or if there are notes on strings that would not exist any more.
pub(crate) fn set_tuning(track: &mut Track, tuning: &[i8]) -> Result<Vec<String>, DomainError> {
    if track.percussion_track {
        return Err(invalid("a percussion track has no tuning"));
    }
    check_tuning(tuning)?;
    let missing =
        |note: &Note| usize::try_from(note.string).is_ok_and(|string| string > tuning.len());
    if let Some((measure, note)) = find_note(track, missing) {
        return Err(DomainError::Invalid(format!(
            "the tuning has {} strings, but there are notes on string {}, first in measure {measure}",
            tuning.len(),
            note.string
        )));
    }
    let moved = track
        .strings
        .iter()
        .zip(tuning)
        .filter(|(old, new)| old.1 != **new);
    let notes = moved
        .map(|((string, old), new)| {
            let difference = i32::from(*new) - i32::from(*old);
            format!("string {string} now sounds {}", semitones(difference))
        })
        .collect();
    let resized = track.strings.len() != tuning.len();
    track.strings = (1..).zip(tuning.iter().copied()).collect();
    if resized {
        resize_diagrams(track);
    }
    Ok(notes)
}

/// Changes the number of frets.
///
/// # Errors
///
/// Fails if there are notes on frets that would not exist any more.
pub(crate) fn set_frets(track: &mut Track, frets: u8) -> Result<(), DomainError> {
    if track.percussion_track {
        return Err(invalid("a percussion track has no frets"));
    }
    check_range("the number of frets", frets, 1..=MAX_FRETS)?;
    if let Some((measure, note)) = find_note(track, |note| note.value > i16::from(frets)) {
        return Err(DomainError::Invalid(format!(
            "the track needs more than {frets} frets: a note in measure {measure} is on fret {}",
            note.value
        )));
    }
    track.fret_count = frets;
    Ok(())
}

/// The mixer settings of a track. A track that shares them with others gets its own if a MIDI
/// channel is free; otherwise the note says who shares them.
pub(crate) fn own_channel(
    song: &mut Song,
    track: TrackIndex,
) -> (&mut MidiChannel, Option<String>) {
    let channel = song.tracks[track.0].channel_index;
    let others: Vec<_> = (0..song.tracks.len())
        .filter(|&other| other != track.0 && song.tracks[other].channel_index == channel)
        .map(|other| TrackIndex(other).to_string())
        .collect();
    let free = if others.is_empty() || song.tracks[track.0].percussion_track {
        None
    } else {
        free_channel(song)
    };
    if let Some(free) = free {
        let number = song.channels[free].channel;
        song.channels[free] = MidiChannel {
            channel: number,
            effect_channel: u8::try_from(free).unwrap_or(number),
            ..song.channels[channel]
        };
        song.tracks[track.0].channel_index = free;
        song.tracks[track.0].port = u8::try_from(free / 16 + 1).unwrap_or(1);
        return (&mut song.channels[free], None);
    }
    let note = (!others.is_empty()).then(|| {
        format!(
            "the MIDI channel is shared, so the sound settings of these tracks changed as well: {}",
            others.join(", ")
        )
    });
    (&mut song.channels[channel], note)
}

/// Where the tracks of a song are after a change, by their former position.
pub(crate) type Moved = Vec<Option<usize>>;

/// Removes tracks. Returns the new positions and notes about what else changed.
///
/// # Errors
///
/// Fails if no track would be left.
pub(crate) fn remove(
    song: &mut Song,
    tracks: &[TrackIndex],
) -> Result<(Moved, Vec<String>), DomainError> {
    let tracks: BTreeSet<usize> = tracks.iter().map(|track| track.0).collect();
    let mut notes: Vec<_> = tracks
        .iter()
        .filter(|&&track| !song.tracks[track].lyrics.is_empty())
        .map(|&track| format!("the lyrics of track {} are gone as well", TrackIndex(track)))
        .collect();
    let tracks: Vec<_> = tracks.into_iter().collect();
    let removed = remove_tracks(song, &tracks).map_err(|error| match error {
        TrackEditError::NothingToRemove => invalid("name at least one track to remove"),
        _ => invalid("a song needs at least one track"),
    })?;
    if removed.tempos_moved > 0 {
        let numbers: Vec<_> = removed
            .tempo_tracks
            .iter()
            .map(|&track| TrackIndex(track).to_string())
            .collect();
        notes.push(format!(
            "tempo changes of removed tracks: {} moved to track {}",
            removed.tempos_moved,
            numbers.join(", ")
        ));
    }
    if removed.tempos_lost > 0 {
        notes.push(format!(
            "tempo changes of removed tracks: {} lost",
            removed.tempos_lost
        ));
    }
    Ok((removed.remap, notes))
}

/// Puts the tracks into a new order.
///
/// # Errors
///
/// Fails if the order does not name each track once.
pub(crate) fn reorder(song: &mut Song, order: &[TrackIndex]) -> Result<Moved, DomainError> {
    let order: Vec<_> = order.iter().map(|track| track.0).collect();
    for track in 0..song.tracks.len() {
        let problem = match order.iter().filter(|&&named| named == track).count() {
            0 => "is missing",
            1 => continue,
            _ => "is named twice",
        };
        return Err(DomainError::Invalid(format!(
            "the order must name every track once, but track {} {problem}",
            TrackIndex(track)
        )));
    }
    reorder_tracks(song, &order).map_err(|error| DomainError::Invalid(error.to_string()))
}

/// What the measures of two tracks hold, for a merge in which a measure can have `voices` voices.
///
/// # Errors
///
/// Fails if the tracks cannot be merged.
pub(crate) fn preview_merge(
    song: &Song,
    first: TrackIndex,
    second: TrackIndex,
    voices: usize,
) -> Result<MergePlan, DomainError> {
    let song = without_similes(song, [first.0, second.0]);
    plan_merge(&song, first.0, second.0, voices).map_err(|error| merge_error(&error))
}

/// Appends a track that combines two others.
///
/// # Errors
///
/// Fails if the tracks cannot be merged.
pub(crate) fn merge(song: &mut Song, request: &MergeRequest) -> Result<MergeOutcome, DomainError> {
    let mut merged = without_similes(song, [request.first, request.second]);
    let outcome = merge_tracks(&mut merged, request).map_err(|error| merge_error(&error))?;
    let Some(mut track) = merged.tracks.pop() else {
        return Err(invalid("the merge created no track"));
    };
    // The lyrics stay with the original tracks.
    for beat in voices_mut(&mut track).flat_map(|voice| &mut voice.beats) {
        beat.lyrics.clear();
    }
    song.tracks.push(track);
    song.channels = merged.channels;
    Ok(outcome)
}

/// The first struck note that `matches`, with its zero-based measure.
fn find_note(track: &Track, matches: impl Fn(&Note) -> bool) -> Option<(MeasureIndex, &Note)> {
    let measures = track.measures.iter().enumerate();
    let mut notes = measures.flat_map(|(bar, measure)| {
        let beats = measure.voices.iter().flat_map(|voice| &voice.beats);
        beats
            .flat_map(|beat| &beat.notes)
            .map(move |note| (MeasureIndex(bar), note))
    });
    notes.find(|(_, note)| note.kind != NoteType::Rest && matches(note))
}

/// Gives the chord diagrams of a track as many strings as the track has.
fn resize_diagrams(track: &mut Track) {
    let count = track.strings.len();
    for beat in voices_mut(track).flat_map(|voice| &mut voice.beats) {
        if let Some(chord) = &mut beat.effect.chord {
            chord.strings.resize(count, -1);
            chord.fingerings.truncate(count);
            let last = i8::try_from(count).unwrap_or(i8::MAX);
            chord
                .barres
                .retain(|barre| barre.end.max(barre.start) <= last);
            chord.gpif_id = None;
        }
    }
    // The crate creates new ones from the chords of the beats.
    track.gpif_diagrams.clear();
}

/// How far a pitch moved, such as "2 semitones lower".
pub(crate) fn semitones(difference: i32) -> String {
    let count = difference.unsigned_abs();
    let unit = if count == 1 { "semitone" } else { "semitones" };
    let direction = if difference < 0 { "lower" } else { "higher" };
    format!("{count} {unit} {direction}")
}

/// A copy of the song in which both tracks have notes instead of simile marks.
fn without_similes(song: &Song, tracks: [usize; 2]) -> Song {
    let mut song = song.clone();
    for track in tracks {
        if let Some(track) = song.tracks.get_mut(track) {
            similes::expand(track);
        }
    }
    song
}

/// The crate counts from 0 in some of its messages.
fn merge_error(error: &MergeError) -> DomainError {
    DomainError::Invalid(match error {
        MergeError::NoTrack { index, count } => {
            format!(
                "track {} does not exist; tracks 1 to {count} are valid",
                index + 1
            )
        }
        MergeError::SameTrack => "a merge needs two different tracks".to_owned(),
        MergeError::DrumsAndPitched => {
            "a percussion track cannot be merged with a track that has strings".to_owned()
        }
        MergeError::NoBar { bar, count } => {
            format!(
                "measure {} does not exist; measures 1 to {count} are valid",
                bar + 1
            )
        }
        MergeError::VoicesDontFit { bar, limit } => format!(
            "measure {} cannot take both tracks: together they have more than the {limit} voices of the file format",
            bar + 1
        ),
    })
}

fn invalid(text: &str) -> DomainError {
    DomainError::Invalid(text.to_owned())
}
