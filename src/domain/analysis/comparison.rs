//
//   comparison.rs
//   guitar_pro_mcp::domain::analysis::comparison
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

//! Compares the notation of two songs.

use std::collections::{BTreeMap, BTreeSet};

use guitarpro::Song;
use guitarpro::analysis::bars::{BarShape, track_bars};
use guitarpro::analysis::notation::{ScoreNotation, score_notation, track_diff};
use guitarpro::model::optimized::global::{InstrumentKind, Score};
use serde::Serialize;

use super::super::music::{HeaderForm, read_headers};
use super::{is_zero, ranges, score};

#[derive(Debug, Serialize)]
pub(crate) struct Comparison {
    /// Whether the notation is the same. Names, sounds and the order of the tracks do not count.
    same: bool,
    /// Measures whose time signature, key, tempo, repeats or marks differ.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    different_measure_attributes: Vec<String>,
    pub(crate) tracks: Vec<TrackPair>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tracks_only_in_song: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tracks_only_in_other: Vec<usize>,
    /// Pairs that did not fit into the result.
    #[serde(skip_serializing_if = "is_zero")]
    pub(crate) tracks_left_out: usize,
}

/// Two tracks that belong together.
#[derive(Debug, Serialize)]
pub(crate) struct TrackPair {
    track: usize,
    other_track: usize,
    same: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    different_tuning_or_capo: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    different_lyrics: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    different_measures: Vec<String>,
    /// Those of the different measures that have the same rhythm and pitches, but other positions,
    /// effects or texts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    same_pitches: Vec<String>,
    /// Those of the different measures that have the same music in another key.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    transposed: Vec<Transposed>,
}

#[derive(Debug, Serialize)]
struct Transposed {
    /// How much higher the other song sounds.
    semitones: i32,
    measures: Vec<String>,
}

/// Compares two songs measure by measure.
pub(crate) fn compare_songs(song: &Song, other: &Song) -> Comparison {
    let scores = (score(song), score(other));
    let notations = (score_notation(&scores.0), score_notation(&scores.1));
    let pairs = pair_tracks(&scores, &notations);
    let unpaired = |count: usize, side: fn(&(usize, usize)) -> usize| {
        let is_alone = |index: &usize| !pairs.iter().any(|pair| side(pair) == *index);
        (0..count).filter(is_alone).map(|index| index + 1).collect()
    };
    Comparison {
        same: notations.0.score_hash() == notations.1.score_hash(),
        different_measure_attributes: if notations.0.timeline == notations.1.timeline {
            Vec::new()
        } else {
            ranges(different_headers(song, other))
        },
        tracks_only_in_song: unpaired(scores.0.tracks.len(), |pair| pair.0),
        tracks_only_in_other: unpaired(scores.1.tracks.len(), |pair| pair.1),
        tracks: pairs
            .iter()
            .map(|&(track, other)| compare_tracks(&scores, track, other))
            .collect(),
        tracks_left_out: 0,
    }
}

/// Finds the tracks that belong together: first those with the same notation, then those with the
/// same name, then those with the fewest different measures.
fn pair_tracks(
    (score, other): &(Score, Score),
    (notation, other_notation): &(ScoreNotation, ScoreNotation),
) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let is_percussion = |score: &Score, track: usize| {
        matches!(score.instruments[track].kind, InstrumentKind::Percussion)
    };
    let mut pair = |distance: &dyn Fn(usize, usize) -> Option<usize>| {
        for track in 0..score.tracks.len() {
            let is_free = |other: &usize| !pairs.iter().any(|pair| pair.1 == *other);
            if pairs.iter().any(|pair| pair.0 == track) {
                continue;
            }
            let candidates = (0..other.tracks.len()).filter(is_free);
            let candidates = candidates.filter_map(|other| {
                // The same place wins among equals.
                Some((distance(track, other)?, track.abs_diff(other), other))
            });
            if let Some((_, _, other)) = candidates.min() {
                pairs.push((track, other));
            }
        }
    };
    pair(&|track, other| {
        (notation.tracks[track].hash == other_notation.tracks[other].hash).then_some(0)
    });
    let same_kind =
        |track: usize, place: usize| is_percussion(score, track) == is_percussion(other, place);
    pair(&|track, place| {
        let has_same_name = score.tracks[track].name == other.tracks[place].name;
        (has_same_name && same_kind(track, place)).then_some(0)
    });
    pair(&|track, place| {
        let diff = || track_diff(score, &score.tracks[track], other, &other.tracks[place]);
        same_kind(track, place).then(|| diff().bars.len())
    });
    pairs.sort_unstable();
    pairs
}

fn compare_tracks((score, other_score): &(Score, Score), track: usize, other: usize) -> TrackPair {
    let (before, after) = (&score.tracks[track], &other_score.tracks[other]);
    let diff = track_diff(score, before, other_score, after);
    let bars = (track_bars(before), track_bars(after));
    let bar = |bars: &[BarShape], bar: usize| bars.get(bar).copied().unwrap_or_default();
    let is_percussion = matches!(score.instruments[track].kind, InstrumentKind::Percussion);
    let different: Vec<_> = diff
        .bars
        .iter()
        .filter_map(|&bar| usize::try_from(bar).ok())
        .collect();
    let mut same_pitches = Vec::new();
    let mut transposed: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for &index in &different {
        let (before, after) = (bar(&bars.0, index), bar(&bars.1, index));
        if before.is_empty() || before.shape != after.shape {
            continue;
        }
        match i32::from(after.base) - i32::from(before.base) {
            0 => same_pitches.push(index),
            semitones if !is_percussion => transposed.entry(semitones).or_default().push(index),
            _ => {}
        }
    }
    TrackPair {
        track: track + 1,
        other_track: other + 1,
        same: diff.is_empty(),
        different_tuning_or_capo: diff.setup,
        different_lyrics: diff.lyrics,
        different_measures: ranges(different),
        same_pitches: ranges(same_pitches),
        transposed: transposed
            .into_iter()
            .map(|(semitones, measures)| Transposed {
                semitones,
                measures: ranges(measures),
            })
            .collect(),
    }
}

/// The zero-based measures at which different things change.
fn different_headers(song: &Song, other: &Song) -> BTreeSet<usize> {
    let changes = |song: &Song| -> BTreeMap<usize, HeaderForm> {
        let forms = read_headers(song).into_iter();
        // Not every format has these, and they are no part of the notation.
        let forms = forms.map(|form| HeaderForm {
            marker_color: None,
            triplet_feel: None,
            ..form
        });
        let forms = forms.map(|form| (form.measure, form));
        forms.collect()
    };
    let (before, after) = (changes(song), changes(other));
    let measures = before.keys().chain(after.keys());
    measures
        .filter(|measure| before.get(measure) != after.get(measure))
        .map(|measure| measure - 1)
        .collect()
}
