//
//   voices.rs
//   guitar_pro_mcp::domain::edit::voices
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

//! The beats of single voices, and simile marks.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ops::Range;

use guitarpro::analysis::repeats::{SimileMark, detect_repeats};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::{Beat, Measure, Note, Song, TimeSignature, Track, Voice};

use super::super::DomainError;
use super::super::music::{
    BeatForm, NoteForm, is_silent, normalize, read_beat, read_voice, time_signature_name,
    write_beat,
};
use super::super::normal::empty_measure;
use super::super::numbers::{MeasureIndex, TrackIndex};
use super::super::similes::{FIRST_OF_TWO, SECOND_OF_TWO, SINGLE, expand, other_half};
use super::super::time::misfit;
use super::lyrics::update_text;

/// The most voices of a measure.
pub(crate) const MAX_VOICES: usize = 4;

/// New beats for a voice.
#[derive(Debug, Clone)]
pub(crate) struct VoiceEdit {
    pub(crate) measure: MeasureIndex,
    /// Zero-based.
    pub(crate) voice: usize,
    pub(crate) beats: Vec<BeatForm>,
}

/// Replaces voices of a track. Returns notes about measures that change as well.
///
/// # Errors
///
/// Fails if a beat is not valid, or if beats do not fill their measure and `allow_incomplete` is
/// not set.
pub(crate) fn write_voices(
    song: &mut Song,
    track: TrackIndex,
    mut edits: Vec<VoiceEdit>,
    allow_incomplete: bool,
) -> Result<Vec<String>, DomainError> {
    edits.sort_by_key(|edit| (edit.measure, edit.voice));
    for pair in edits.windows(2) {
        let (first, second) = (&pair[0], &pair[1]);
        if (first.measure, first.voice) == (second.measure, second.voice) {
            return Err(DomainError::Invalid(format!(
                "{} is there twice",
                place(first)
            )));
        }
    }
    let Song {
        tracks,
        measure_headers,
        ..
    } = song;
    let track = &mut tracks[track.0];
    let before = track.clone();
    let mut written = Vec::new();
    for edit in edits {
        let bar = edit.measure.0;
        if edit.voice >= MAX_VOICES {
            return Err(DomainError::Invalid(format!(
                "the voice must be 1 to {MAX_VOICES}, not {}",
                edit.voice + 1
            )));
        }
        if track.measures[bar].simile_mark.is_some() {
            expand_marks(track, &(bar..bar + 1));
        }
        let signature = &measure_headers[bar].time_signature;
        if edit.beats.is_empty() {
            clear_voice(&mut track.measures[bar], edit.voice, signature);
            written.push(bar);
        } else if let Some(beats) = write_beats(track, &edit)? {
            if let Some((order, length)) = misfit(&beats, signature)
                && !allow_incomplete
            {
                let problem = match order {
                    Ordering::Greater => format!("the beats are {length} too long"),
                    _ => format!("{length} is missing"),
                };
                return Err(DomainError::Invalid(format!(
                    "{}: {problem} in {} time; allow_incomplete accepts that",
                    place(&edit),
                    time_signature_name(signature)
                )));
            }
            let voices = &mut track.measures[bar].voices;
            if voices.len() <= edit.voice {
                voices.resize_with(edit.voice + 1, Voice::default);
            }
            voices[edit.voice].beats = beats;
            written.push(bar);
        }
    }
    update_text(&before, track);
    let changed: Vec<_> = changed_marks(&before, track)
        .into_iter()
        .filter(|bar| !written.contains(bar))
        .map(|bar| MeasureIndex(bar).to_string())
        .collect();
    if changed.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![format!(
        "these measures have simile marks and now repeat the new notes: {}",
        changed.join(", ")
    )])
}

/// Replaces zero-based measures that repeat the one or two before them by simile marks. Returns
/// these measures, and the first ones of groups of four that repeat the four before them, for
/// which there is no mark.
pub(crate) fn apply_marks(
    song: &mut Song,
    track: TrackIndex,
    range: &Range<usize>,
) -> (Vec<usize>, Vec<usize>) {
    let score = legacy_song_to_loaded_score(song).score;
    let track = &mut song.tracks[track.0];
    let Some(converted) = score
        .tracks
        .iter()
        .find(|other| usize::from(other.id.0) == track.measures[0].track_index)
    else {
        return (Vec::new(), Vec::new());
    };
    let found = detect_repeats(converted, &score.timeline);
    // The index of a measure in the crate's score may start at another number.
    let bars = converted.measures.keys().enumerate();
    let found: Vec<_> = bars
        .filter_map(|(bar, index)| Some((bar, *found.get(index)?)))
        .collect();
    let forms: Vec<_> = track
        .measures
        .iter()
        .map(|measure| measure_forms(measure, track.percussion_track))
        .collect();
    let can_repeat = |bar: usize, distance: usize| {
        let has_syllables = |beat: &BeatForm| !beat.syllables.is_empty();
        range.contains(&bar)
            && track.measures[bar].simile_mark.is_none()
            && forms[bar] == forms[bar - distance]
            && !forms[bar].iter().flatten().any(has_syllables)
    };
    let is_rest = |bar: usize| forms[bar].iter().all(|beats| is_silent(beats));
    let mut marks = Vec::new();
    let mut groups_of_four = Vec::new();
    let mut rest = found.as_slice();
    while let Some((bar, mark)) = rest.first().copied() {
        let length = match mark {
            SimileMark::Single => 1,
            SimileMark::Double => 2,
            SimileMark::Fourth => 4,
        };
        rest = rest.get(length..).unwrap_or_default();
        match mark {
            SimileMark::Single if can_repeat(bar, 1) && !is_rest(bar) => marks.push((bar, SINGLE)),
            SimileMark::Double if can_repeat(bar, 2) && can_repeat(bar + 1, 2) => {
                marks.extend([(bar, FIRST_OF_TWO), (bar + 1, SECOND_OF_TWO)]);
            }
            SimileMark::Fourth if range.contains(&bar) => groups_of_four.push(bar),
            _ => {}
        }
    }
    for (bar, mark) in &marks {
        let measure = &mut track.measures[*bar];
        measure.simile_mark = Some((*mark).to_owned());
        measure.voices = vec![Voice::default()];
    }
    (
        marks.into_iter().map(|(bar, _)| bar).collect(),
        groups_of_four,
    )
}

/// Replaces simile marks in a range of zero-based measures by notes and returns the measures.
pub(crate) fn expand_marks(track: &mut Track, range: &Range<usize>) -> Vec<usize> {
    let marked = range
        .clone()
        .filter(|&bar| track.measures[bar].simile_mark.is_some());
    let bars: BTreeSet<_> = marked
        .flat_map(|bar| [Some(bar), other_half(track, bar)])
        .flatten()
        .collect();
    let mut expanded = track.clone();
    expand(&mut expanded);
    for &bar in &bars {
        track.measures[bar] = expanded.measures[bar].clone();
    }
    bars.into_iter().collect()
}

fn place(edit: &VoiceEdit) -> String {
    format!("measure {}, voice {}", edit.measure, edit.voice + 1)
}

/// The beats of all voices that have any.
fn measure_forms(measure: &Measure, percussion: bool) -> Vec<Vec<BeatForm>> {
    let voices = measure.voices.iter();
    let forms = voices.map(|voice| read_voice(voice, percussion));
    forms.filter(|beats| !beats.is_empty()).collect()
}

/// The measures with simile marks that sound different in `after`.
fn changed_marks(before: &Track, after: &Track) -> Vec<usize> {
    let expanded = |track: &Track| {
        let mut track = track.clone();
        expand(&mut track);
        track
    };
    let (old, new) = (expanded(before), expanded(after));
    let forms =
        |track: &Track, bar: usize| measure_forms(&track.measures[bar], track.percussion_track);
    (0..after.measures.len())
        .filter(|&bar| {
            after.measures[bar].simile_mark.is_some() && forms(&old, bar) != forms(&new, bar)
        })
        .collect()
}

/// Voice 1 gets rests, any other voice is removed.
fn clear_voice(measure: &mut Measure, voice: usize, signature: &TimeSignature) {
    if voice == 0 {
        let rests = empty_measure(signature)
            .voices
            .into_iter()
            .next()
            .unwrap_or_default();
        match measure.voices.first_mut() {
            Some(first) => first.beats = rests.beats,
            None => measure.voices.push(rests),
        }
        return;
    }
    if let Some(voice) = measure.voices.get_mut(voice) {
        voice.beats.clear();
    }
    while measure.voices.len() > 1
        && measure
            .voices
            .last()
            .is_some_and(|voice| voice.beats.is_empty())
    {
        measure.voices.pop();
    }
}

/// Converts the beats of an edit, or returns `None` if they are what is there already.
fn write_beats(track: &Track, edit: &VoiceEdit) -> Result<Option<Vec<Beat>>, DomainError> {
    let percussion = track.percussion_track;
    let voice = track.measures[edit.measure.0].voices.get(edit.voice);
    let old = voice
        .map(|voice| voice.beats.as_slice())
        .unwrap_or_default();
    let mut beats: Vec<Beat> = Vec::with_capacity(edit.beats.len());
    let mut unchanged = old.len() == edit.beats.len();
    for (index, form) in edit.beats.iter().enumerate() {
        let mut form = normalize(form, percussion);
        let fail = |reason: String| {
            DomainError::Invalid(format!("{}, beat {}: {reason}", place(edit), index + 1))
        };
        // Beats that were inserted or removed move those after them.
        let from_end = (old.len() + index).checked_sub(edit.beats.len());
        let candidates = [Some(index), from_end];
        let mut candidates = candidates
            .into_iter()
            .flatten()
            .filter_map(|at| old.get(at));
        if let Some(same) = candidates.find(|beat| read_beat(beat, percussion) == form) {
            unchanged &= old.get(index).is_some_and(|beat| beat == same);
            beats.push(same.clone());
            continue;
        }
        unchanged = false;
        for note in form.notes.iter_mut().filter(|note| note.tie) {
            hold(note, track, edit, &beats).map_err(fail)?;
        }
        let model = old.get(index).filter(|beat| {
            let old = read_beat(beat, percussion);
            (old.duration, old.dots, old.tuplet) == (form.duration, form.dots, form.tuplet)
        });
        let beat = write_beat(&form, model, track).map_err(fail)?;
        if index == 0 && starts_with_tempo(&beat) {
            return Err(fail(
                "update_measures sets the tempo at the start of a measure".to_owned(),
            ));
        }
        beats.push(beat);
    }
    Ok((!unchanged).then_some(beats))
}

fn starts_with_tempo(beat: &Beat) -> bool {
    let change = beat.effect.mix_table_change.as_ref();
    let tempo = change.and_then(|change| change.tempo.as_ref());
    tempo.is_some_and(|tempo| tempo.duration == 0)
}

/// Gives a tied note the fret of the note that it holds.
fn hold(
    note: &mut NoteForm,
    track: &Track,
    edit: &VoiceEdit,
    before: &[Beat],
) -> Result<(), String> {
    let same_place = |other: &&Note| match note.string {
        Some(string) => other.string == string,
        None => Some(other.value) == note.percussion,
    };
    let last = |beats: &[Beat]| -> Option<i16> {
        let mut notes = beats.iter().rev().flat_map(|beat| &beat.notes);
        notes.find(same_place).map(|note| note.value)
    };
    let held = last(before).or_else(|| {
        let bar = edit.measure.0.checked_sub(1)?;
        let mut track = track.clone();
        expand(&mut track);
        last(&track.measures[bar].voices.get(edit.voice)?.beats)
    });
    let what = match note.string {
        Some(string) => format!("string {string}"),
        None => "this percussion key".to_owned(),
    };
    let Some(held) = held else {
        return Err(format!("the tie has no note to hold on {what}"));
    };
    match note.fret {
        _ if note.string.is_none() => {}
        None => note.fret = Some(held),
        Some(fret) if fret == held => {}
        Some(fret) => {
            return Err(format!(
                "the tie on {what} holds fret {held}, not fret {fret}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::music::read_voice;
    use super::*;
    use crate::test_songs;

    #[test]
    fn writing_back_every_voice_changes_nothing() {
        for song in test_songs::all() {
            for (index, track) in song.tracks.iter().enumerate() {
                let mut edits = Vec::new();
                for (bar, measure) in track.measures.iter().enumerate() {
                    for (voice, content) in measure.voices.iter().enumerate() {
                        let beats = read_voice(content, track.percussion_track);
                        if !beats.is_empty() {
                            edits.push(VoiceEdit {
                                measure: MeasureIndex(bar),
                                voice,
                                beats,
                            });
                        }
                    }
                }
                let mut written = song.clone();
                let notes = write_voices(&mut written, TrackIndex(index), edits, false).unwrap();
                assert!(notes.is_empty());
                assert_eq!(format!("{written:?}"), format!("{song:?}"));
            }
        }
    }
}
