//
//   headers.rs
//   guitar_pro_mcp::domain::edit::headers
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

//! Changes that apply to a measure in all tracks.

use std::ops::Range;

use guitarpro::model::legacy::headers::Marker;
use guitarpro::{Song, TimeSignature, TripletFeel};
use schemars::JsonSchema;
use serde::Deserialize;

use super::super::DomainError;
use super::super::create::{check_range, check_tempo, parse_time_signature};
use super::super::music::{
    DEFAULT_MARKER_COLOR, DirectionForm, TripletFeelForm, is_silent, read_voice,
    time_signature_name,
};
use super::super::names::{parse_color, parse_key};
use super::super::normal::empty_measure;
use super::super::numbers::{MeasureIndex, TrackIndex, measure_range};
use super::super::similes::{distance, expand};
use super::super::time::misfit;
use super::voices::expand_marks;

/// The most often that a section can be played.
const MAX_PLAYS: u8 = 100;
/// The most passes of a repeat that can have their own ending.
const MAX_ENDINGS: u8 = 8;

/// Changes to a range of measures. Properties that are not given stay as they are.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeaderChange {
    /// First measure.
    pub(crate) from: usize,
    /// Last measure. Default: the first one.
    pub(crate) to: Option<usize>,
    /// Such as "3/4". Applies only to these measures, like key and triplet_feel.
    pub(crate) time_signature: Option<String>,
    /// Such as "G major" or "F# minor".
    pub(crate) key: Option<String>,
    /// Quarter notes per minute, 1 to 999, from the first of these measures until the next change.
    pub(crate) tempo: Option<i64>,
    /// How eighth or sixteenth notes swing.
    pub(crate) triplet_feel: Option<TripletFeelForm>,
    /// A repeat starts at the first of these measures.
    pub(crate) repeat_start: Option<bool>,
    /// The repeat ends with the last of these measures; how often the section plays in total.
    /// 0 removes the repeat sign.
    pub(crate) repeat_end_plays: Option<u8>,
    /// Play these measures only on these passes of the repeat, such as [1]. [] removes them.
    pub(crate) endings: Option<Vec<u8>>,
    /// Name of the section that starts at the first of these measures. "" removes it.
    pub(crate) marker: Option<String>,
    /// Colour of the marker, such as "#ff0000".
    pub(crate) marker_color: Option<String>,
    /// Signs and jumps at the first of these measures. [] removes them.
    pub(crate) directions: Option<Vec<DirectionForm>>,
    /// Double bar line after the last of these measures.
    pub(crate) double_bar: Option<bool>,
    /// Without a metre.
    pub(crate) free_time: Option<bool>,
}

/// Changes measures.
///
/// # Errors
///
/// Fails if a value is not valid, or if beats do not fit a new time signature and
/// `allow_incomplete` is not set.
pub(crate) fn update_headers(
    song: &mut Song,
    change: &HeaderChange,
    allow_incomplete: bool,
) -> Result<(), DomainError> {
    let range = measure_range(song, change.from, change.to)?;
    if let Some(signature) = &change.time_signature {
        let signature = parse_time_signature(signature)?;
        set_time_signature(song, &range, &signature, allow_incomplete)?;
    }
    if let Some(tempo) = change.tempo {
        let tempo = check_tempo(tempo)?;
        for header in &mut song.measure_headers[range.clone()] {
            header.tempo = 0;
        }
        if range.start == 0 {
            song.tempo = tempo;
        } else {
            song.measure_headers[range.start].tempo = tempo.into();
        }
    }
    let key = change.key.as_deref().map(parse_key).transpose()?;
    let mut endings = 0;
    for &ending in change.endings.iter().flatten() {
        check_range("an ending", ending, 1..=MAX_ENDINGS)?;
        endings |= 1 << (ending - 1);
    }
    for header in &mut song.measure_headers[range.clone()] {
        if let Some(key) = &key {
            header.key_signature = key.clone();
        }
        if let Some(feel) = change.triplet_feel {
            header.triplet_feel = match feel {
                TripletFeelForm::None => TripletFeel::None,
                TripletFeelForm::Eighth => TripletFeel::Eighth,
                TripletFeelForm::Sixteenth => TripletFeel::Sixteenth,
            };
        }
        if change.endings.is_some() {
            header.repeat_alternative = endings;
        }
        if let Some(free) = change.free_time {
            header.free_time = free;
        }
    }
    let first = &mut song.measure_headers[range.start];
    if let Some(start) = change.repeat_start {
        first.repeat_open = start;
    }
    if let Some(title) = &change.marker {
        let color = first
            .marker
            .take()
            .map_or(DEFAULT_MARKER_COLOR, |marker| marker.color);
        first.marker = (!title.is_empty()).then(|| Marker {
            title: title.clone(),
            color,
        });
    }
    if let Some(color) = &change.marker_color {
        let color = parse_color(color)?;
        let Some(marker) = &mut first.marker else {
            return Err(DomainError::Invalid(format!(
                "measure {} has no marker that could have a colour",
                MeasureIndex(range.start)
            )));
        };
        marker.color = color;
    }
    if let Some(directions) = &change.directions {
        first.directions = directions.iter().filter_map(|form| form.sign()).collect();
    }
    let last = &mut song.measure_headers[range.end - 1];
    if let Some(plays) = change.repeat_end_plays {
        last.repeat_close = match plays {
            0 => -1,
            2..=MAX_PLAYS => i8::try_from(plays - 1).unwrap_or(i8::MAX),
            _ => {
                return Err(DomainError::Invalid(format!(
                    "repeat_end_plays must be 2 to {MAX_PLAYS}, or 0 to remove the sign, not {plays}"
                )));
            }
        };
    }
    if let Some(double) = change.double_bar {
        last.double_bar = double;
    }
    Ok(())
}

/// Gives measures a new time signature. Rests adapt to it.
fn set_time_signature(
    song: &mut Song,
    range: &Range<usize>,
    new: &TimeSignature,
    allow_incomplete: bool,
) -> Result<(), DomainError> {
    let is_same = |old: &TimeSignature| time_signature_name(old) == time_signature_name(new);
    let changed: Vec<_> = range
        .clone()
        .filter(|&bar| !is_same(&song.measure_headers[bar].time_signature))
        .collect();
    let Song {
        tracks,
        measure_headers,
        ..
    } = song;
    for (index, track) in tracks.iter_mut().enumerate() {
        // Marks that repeat a measure of another length would not fit any more.
        let mut expanded = track.clone();
        expand(&mut expanded);
        for bar in 0..track.measures.len() {
            let Some(mark) = track.measures[bar].simile_mark.as_deref() else {
                continue;
            };
            let model = bar.saturating_sub(distance(mark));
            if changed.contains(&bar) != changed.contains(&model) {
                expand_marks(track, &(bar..bar + 1));
            }
        }
        for &bar in &changed {
            for (voice, played) in expanded.measures[bar].voices.iter().enumerate() {
                let beats = read_voice(played, track.percussion_track);
                if beats.is_empty() || misfit(&played.beats, new).is_none() {
                    continue;
                }
                if is_silent(&beats) {
                    if track.measures[bar].simile_mark.is_none() {
                        let mut rests = empty_measure(new).voices;
                        track.measures[bar].voices[voice].beats = rests.remove(0).beats;
                    }
                } else if !allow_incomplete {
                    return Err(DomainError::Invalid(format!(
                        "the beats of track {} in measure {} do not fit {}; allow_incomplete accepts that",
                        TrackIndex(index),
                        MeasureIndex(bar),
                        time_signature_name(new)
                    )));
                }
            }
        }
    }
    for bar in changed {
        measure_headers[bar].time_signature = new.clone();
    }
    Ok(())
}
