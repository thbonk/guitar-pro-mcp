//
//   measures.rs
//   guitar_pro_mcp::domain::edit::measures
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

//! Inserted, copied and removed measures.

use std::ops::Range;

use guitarpro::{Measure, MeasureHeader, Song, Track};

use super::super::DomainError;
use super::super::create::MAX_MEASURES;
use super::super::normal::empty_measure;
use super::super::numbers::MeasureIndex;
use super::super::similes::{distance, expand, other_half};
use super::lyrics::update_text;

/// What to insert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Content {
    /// This many empty measures.
    Empty(usize),
    /// Copies of these zero-based measures, this many times.
    Copies(Range<usize>, usize),
}

/// Inserts measures at a zero-based position into all tracks and returns how many.
///
/// # Errors
///
/// Fails if the song would get too long.
pub(crate) fn insert(
    song: &mut Song,
    position: usize,
    content: &Content,
) -> Result<usize, DomainError> {
    let count = match content {
        Content::Empty(count) => *count,
        Content::Copies(range, times) => range.len().saturating_mul(*times),
    };
    let measures = song.measure_headers.len();
    if count == 0 {
        return Err(DomainError::Invalid("count must be at least 1".to_owned()));
    }
    if count > MAX_MEASURES.saturating_sub(measures) {
        return Err(DomainError::Invalid(format!(
            "a song can have at most {MAX_MEASURES} measures; this one has {measures}"
        )));
    }
    let new: Vec<_> = match content {
        Content::Empty(count) => vec![Origin::Empty(position.min(measures - 1)); *count],
        Content::Copies(range, times) => (0..*times)
            .flat_map(|_| range.clone())
            .map(Origin::Copied)
            .collect(),
    };
    let mut origins: Vec<_> = (0..measures).map(Origin::Kept).collect();
    origins.splice(position..position, new);
    rearrange(song, &origins);
    Ok(count)
}

/// Removes these zero-based measures from all tracks. Returns notes about incomplete repeats.
///
/// # Errors
///
/// Fails if no measure would be left.
pub(crate) fn remove(song: &mut Song, range: Range<usize>) -> Result<Vec<String>, DomainError> {
    if range.len() >= song.measure_headers.len() {
        return Err(DomainError::Invalid(
            "a song needs at least one measure".to_owned(),
        ));
    }
    let notes = repeats(&song.measure_headers)
        .into_iter()
        .filter(|(open, close)| range.contains(open) != range.contains(close))
        .map(|(open, close)| {
            let (open, close) = (MeasureIndex(open), MeasureIndex(close));
            format!("the repeat from former measure {open} to {close} is incomplete now")
        })
        .collect();
    let origins: Vec<_> = (0..song.measure_headers.len())
        .filter(|bar| !range.contains(bar))
        .map(Origin::Kept)
        .collect();
    rearrange(song, &origins);
    Ok(notes)
}

/// Where a measure of the new song comes from. Measures are zero-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// This measure, unchanged.
    Kept(usize),
    /// A copy of this measure.
    Copied(usize),
    /// A new measure with the time signature and key of this one.
    Empty(usize),
}

impl Origin {
    /// The measure whose notes it has.
    fn music(self) -> Option<usize> {
        match self {
            Self::Kept(bar) | Self::Copied(bar) => Some(bar),
            Self::Empty(_) => None,
        }
    }
}

/// Builds the measures of all tracks anew, one for each origin.
fn rearrange(song: &mut Song, origins: &[Origin]) {
    let tempos = Tempos::new(song);
    let headers = origins.iter().map(|origin| match *origin {
        Origin::Kept(bar) => song.measure_headers[bar].clone(),
        Origin::Copied(bar) => MeasureHeader {
            // Two segnos or codas would change what the jumps mean.
            directions: Vec::new(),
            ..song.measure_headers[bar].clone()
        },
        Origin::Empty(bar) => {
            let like = &song.measure_headers[bar];
            MeasureHeader {
                time_signature: like.time_signature.clone(),
                key_signature: like.key_signature.clone(),
                triplet_feel: like.triplet_feel.clone(),
                ..MeasureHeader::default()
            }
        }
    });
    song.measure_headers = headers.collect();
    tempos.restore(song, origins);
    for track in &mut song.tracks {
        let before = track.clone();
        track.measures = rearranged(&before, origins, &song.measure_headers);
        update_text(&before, track);
    }
    song.sync_points = song
        .sync_points
        .drain(..)
        .filter_map(|mut point| {
            let bar = usize::try_from(point.bar_index).ok()?;
            let place = origins
                .iter()
                .position(|origin| *origin == Origin::Kept(bar))?;
            point.bar_index = i32::try_from(place).ok()?;
            Some(point)
        })
        .collect();
}

/// The measures of a track in their new order. Simile marks that would repeat another measure
/// than before become notes.
fn rearranged(track: &Track, origins: &[Origin], headers: &[MeasureHeader]) -> Vec<Measure> {
    let mut expanded = track.clone();
    expand(&mut expanded);
    let music = |place: usize| origins.get(place).and_then(|origin| origin.music());
    let repeats_the_same = |place: usize, bar: usize| {
        let mark = track.measures[bar].simile_mark.as_deref();
        let distance = mark.map_or(0, distance);
        let model = place.checked_sub(distance).and_then(music);
        model.is_some() && model == bar.checked_sub(distance)
    };
    let keeps_mark = |place: usize, bar: usize| {
        repeats_the_same(place, bar)
            && other_half(track, bar).is_none_or(|other| {
                let other_place = (place + other).checked_sub(bar);
                other_place.is_some_and(|place| {
                    music(place) == Some(other) && repeats_the_same(place, other)
                })
            })
    };
    let origins = origins.iter().enumerate();
    origins
        .map(|(place, origin)| match origin.music() {
            None => empty_measure(&headers[place].time_signature),
            Some(bar) if keeps_mark(place, bar) => track.measures[bar].clone(),
            Some(bar) => expanded.measures[bar].clone(),
        })
        .collect()
}

/// The tempo at the start of each measure and after its last change within the measure.
struct Tempos(Vec<(i32, Option<i32>)>);

impl Tempos {
    fn new(song: &Song) -> Self {
        let mut current = i32::from(song.tempo);
        let bars = song.measure_headers.iter().enumerate();
        let tempos = bars.map(|(bar, header)| {
            if header.tempo > 0 {
                current = header.tempo;
            }
            let start = current;
            let last = last_change(song, bar);
            current = last.unwrap_or(current);
            (start, last)
        });
        Self(tempos.collect())
    }

    /// Adds tempo changes where the music would play at another tempo than before.
    fn restore(&self, song: &mut Song, origins: &[Origin]) {
        let first = origins.first().and_then(|origin| origin.music());
        if let Some(bar) = first {
            song.tempo = i16::try_from(self.0[bar].0).unwrap_or(song.tempo);
        }
        let mut current = i32::from(song.tempo);
        for (place, (header, origin)) in song.measure_headers.iter_mut().zip(origins).enumerate() {
            let Some(bar) = origin.music() else {
                continue;
            };
            let (start, last) = self.0[bar];
            if place == 0 {
                header.tempo = 0;
            } else if start != current {
                header.tempo = start;
            }
            current = last.unwrap_or(start);
        }
    }
}

/// The last tempo change within a measure in any track.
fn last_change(song: &Song, bar: usize) -> Option<i32> {
    let measures = song
        .tracks
        .iter()
        .filter_map(|track| track.measures.get(bar));
    let beats = measures
        .flat_map(|measure| &measure.voices)
        .flat_map(|voice| &voice.beats);
    let changes = beats.filter_map(|beat| {
        let tempo = beat.effect.mix_table_change.as_ref()?.tempo.as_ref()?;
        Some((beat.start, i32::from(tempo.value)))
    });
    changes
        .max_by_key(|(start, _)| *start)
        .map(|(_, tempo)| tempo)
}

/// Repeats that have both a start and an end sign, as zero-based measures.
fn repeats(headers: &[MeasureHeader]) -> Vec<(usize, usize)> {
    let mut open = None;
    let mut repeats = Vec::new();
    for (bar, header) in headers.iter().enumerate() {
        if header.repeat_open {
            open = Some(bar);
        }
        if header.repeat_close >= 0
            && let Some(open) = open.take()
        {
            repeats.push((open, bar));
        }
    }
    repeats
}
