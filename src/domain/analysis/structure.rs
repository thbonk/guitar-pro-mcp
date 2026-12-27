//
//   structure.rs
//   guitar_pro_mcp::domain::analysis::structure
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

//! Sections, repeats and the order in which the measures play.

use guitarpro::Song;
use guitarpro::analysis::repeats::{
    NavEvent, PlayedBar, RepeatBlock, RepeatsReport, track_simile_runs,
};
use guitarpro::analysis::section_form::{
    SectionFormOptions, TrackForm, cluster_label, section_form,
};
use guitarpro::convert::optimized::legacy::build_timeline;
use serde::Serialize;

use super::super::numbers::TrackIndex;
use super::{expanded, range_name, ranges};

/// How similar sections are that share a letter, and how similar those are that share its primes.
const SIMILAR: f64 = 0.75;
const ALMOST_EQUAL: f64 = 0.9;
/// Fewest measures of a section.
const SHORTEST_SECTION: usize = 2;

#[derive(Debug, Serialize)]
pub(crate) struct Structure {
    written_measures: usize,
    sounding_measures: usize,
    /// "markers", "repeats" or "equal lengths": what the sections are cut by.
    sections_from: &'static str,
    pub(crate) sections: Vec<Section>,
    pub(crate) tracks: Vec<TrackLabels>,
    pub(crate) repeats: Vec<Repeat>,
    /// Ranges of measures in the order in which they sound.
    pub(crate) play_order: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) simile_marks: Vec<SimileMarks>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Section {
    /// The same letter for sections that are alike in all tracks.
    label: String,
    measures: String,
    /// The marker at the start.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// One label for each section; a prime marks a variant.
#[derive(Debug, Serialize)]
pub(crate) struct TrackLabels {
    track: usize,
    labels: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Repeat {
    measures: String,
    /// How often it plays in total.
    plays: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    endings: Vec<Ending>,
}

#[derive(Debug, Serialize)]
struct Ending {
    measure: usize,
    passes: Vec<u8>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SimileMarks {
    track: usize,
    measures: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    repeat_measures: Option<String>,
}

/// Describes how the song is built, seen by one track or by all.
pub(crate) fn analyze_structure(song: &Song, track: Option<TrackIndex>) -> Structure {
    let report = RepeatsReport::new(song, &build_timeline(song), None, None);
    let mut written = expanded(song);
    let first = track.map_or(0, |track| track.0);
    if track.is_some() {
        written.tracks = vec![written.tracks.swap_remove(first)];
    }
    let options = SectionFormOptions {
        threshold: SIMILAR,
        variant_threshold: ALMOST_EQUAL,
        min_section: SHORTEST_SECTION,
        window: 0,
    };
    let forms = section_form(&written, &options, None);
    let marks = song.tracks.iter().enumerate();
    let marks = marks.filter(|(index, _)| track.is_none_or(|track| track.0 == *index));
    let marks = marks.flat_map(|(index, track)| {
        let runs = track_simile_runs(track).into_iter();
        runs.map(move |run| SimileMarks {
            track: index + 1,
            measures: number_range(run.bars()),
            repeat_measures: run.source_bars().map(number_range),
        })
    });
    let mut notes = Vec::new();
    if report.sounding_skips_jumps {
        notes.push("the play order leaves out a jump that cannot be followed".to_owned());
    }
    if report.sounding_truncated || report.play_sequence_truncated {
        notes.push(
            "the play order is incomplete because the song plays too many measures".to_owned(),
        );
    }
    Structure {
        written_measures: report.written_measures,
        sounding_measures: report.sounding_measures,
        sections_from: section_source(song),
        sections: common_sections(&forms),
        tracks: (first + 1..)
            .zip(&forms)
            .map(|(track, form)| TrackLabels {
                track,
                labels: form
                    .sections
                    .iter()
                    .map(|section| section.label.clone())
                    .collect(),
            })
            .collect(),
        repeats: report
            .repeat_blocks
            .iter()
            .map(|block| Repeat {
                measures: range_name((block.open_idx, block.close_idx)),
                plays: block.plays,
                endings: endings(block, &report.navigation_events),
            })
            .collect(),
        play_order: play_order(song, &report.play_sequence),
        simile_marks: marks.collect(),
        notes,
    }
}

fn number_range((first, last): (usize, usize)) -> String {
    range_name((first.saturating_sub(1), last.saturating_sub(1)))
}

/// What the crate cuts the sections by.
fn section_source(song: &Song) -> &'static str {
    let headers = song.measure_headers.iter().enumerate();
    let mut later = headers.clone().skip(1);
    if later.any(|(_, header)| header.marker.is_some()) {
        return "markers";
    }
    let count = song.measure_headers.len();
    let mut headers = headers;
    let is_cut = headers.any(|(index, header)| {
        (header.repeat_open && index > 0) || (header.repeat_close >= 0 && index + 1 < count)
    });
    if is_cut { "repeats" } else { "equal lengths" }
}

/// Gives the same letter to sections that have the same labels in every track.
fn common_sections(forms: &[TrackForm]) -> Vec<Section> {
    let Some(first) = forms.first() else {
        return Vec::new();
    };
    let mut known: Vec<Vec<&str>> = Vec::new();
    let sections = first.sections.iter().enumerate();
    sections
        .map(|(index, section)| {
            let tracks = forms.iter().filter_map(|form| form.sections.get(index));
            let labels: Vec<_> = tracks.map(|section| section.label.as_str()).collect();
            let letter = known.iter().position(|other| *other == labels);
            let letter = letter.unwrap_or_else(|| {
                known.push(labels);
                known.len() - 1
            });
            Section {
                label: cluster_label(letter),
                measures: number_range((section.bar_start, section.bar_end)),
                name: section.name.clone(),
            }
        })
        .collect()
}

/// The measures in the order in which they sound. A range ends where a repeat ends, also when the
/// next measure follows.
fn play_order(song: &Song, bars: &[PlayedBar]) -> Vec<String> {
    let measures: Vec<_> = bars
        .iter()
        .map(|bar| usize::from(bar.bar_number.saturating_sub(1)))
        .collect();
    let is_repeat_end = |measure: usize| {
        let header = song.measure_headers.get(measure);
        header.is_some_and(|header| header.repeat_close >= 0)
    };
    let parts = measures.chunk_by(|&measure, _| !is_repeat_end(measure));
    parts
        .flat_map(|part| ranges(part.iter().copied()))
        .collect()
}

/// The endings of a repeat. The last one is behind the end of the repeat.
fn endings(block: &RepeatBlock, marks: &[NavEvent]) -> Vec<Ending> {
    let ending = |mark: &NavEvent| Ending {
        measure: usize::from(mark.bar),
        passes: mark.volta.clone(),
    };
    let marks = marks.iter().filter(|mark| !mark.volta.is_empty());
    let mut endings: Vec<Ending> = Vec::new();
    for mark in marks.filter(|mark| usize::from(mark.bar) > block.open_idx) {
        let is_inside = usize::from(mark.bar) <= block.close_idx + 1;
        let follows = usize::from(mark.bar) == endings.last().map_or(0, |last| last.measure) + 1;
        if is_inside || follows {
            endings.push(ending(mark));
        }
    }
    endings
}
