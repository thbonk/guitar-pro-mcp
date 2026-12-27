//
//   sections.rs
//   guitar_pro_mcp::mcp::sections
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

//! The parts of `read_song`.

use std::collections::HashSet;

use guitarpro::{PageSetup, Song, Track};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::output::MAX_RESULT_BYTES;
use super::overview::Overview;
use crate::domain::Document;
use crate::domain::edit::song::PageElement;
use crate::domain::layout::LayoutForm;
use crate::domain::music::{HeaderForm, read_headers};
use crate::domain::names::color_name;
use crate::domain::numbers::TrackIndex;
use crate::storage::{ArchiveEntry, OTHER_FILE, file_kind};

/// Room for the notes about cut lists.
const NOTE_BYTES: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Section {
    Mixer,
    /// Colour, frets, short name and display settings of the tracks.
    Notation,
    Lyrics,
    ChordDiagrams,
    PageSetup,
    /// Files inside the song file, such as a backing track.
    EmbeddedFiles,
    /// Links between measures and the backing track.
    SyncPoints,
    /// Display hints from a layout file next to the song file.
    Layout,
}

/// The result of `read_song`: either the overview or the requested sections.
#[derive(Debug, Default, Serialize)]
pub(crate) struct SongDetails {
    pub(crate) song: String,
    #[serde(flatten)]
    pub(crate) overview: Option<SongOverview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mixer: Option<Vec<Mixer>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) notation: Option<Vec<Notation>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) lyrics: Option<Vec<LyricLine>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) chord_diagrams: Option<Vec<ChordDiagram>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) page_setup: Option<Page>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) embedded_files: Option<Vec<EmbeddedFile>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sync_points: Option<Vec<SyncPointEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) layout: Option<Layout>,
    /// Lists that were cut, and how to get the rest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) incomplete: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SongOverview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) format: Option<String>,
    pub(crate) unsaved_changes: bool,
    #[serde(flatten)]
    pub(crate) overview: Overview,
    #[serde(flatten)]
    pub(crate) metadata: Metadata,
    pub(crate) measure_changes: Vec<HeaderForm>,
    /// Sections with content. Mixer and notation are always available.
    pub(crate) more_sections: Vec<Section>,
}

/// Metadata that the short overview does not show.
#[derive(Debug, Serialize)]
pub(crate) struct Metadata {
    #[serde(skip_serializing_if = "str::is_empty")]
    subtitle: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    album: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    words: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    music: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    copyright: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    transcriber: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    instructions: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notices: Vec<String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    tempo_name: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    tempo_hidden: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Mixer {
    track: usize,
    volume: i8,
    pan: i8,
    chorus: i8,
    reverb: i8,
    phaser: i8,
    tremolo: i8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    mute: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    solo: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Notation {
    track: usize,
    #[serde(skip_serializing_if = "str::is_empty")]
    short_name: String,
    color: String,
    frets: u8,
    visible: bool,
    tablature: bool,
    standard_notation: bool,
    show_rhythm: bool,
    show_tuning: bool,
    diagrams_below: bool,
    diagram_list: bool,
    diagrams_in_score: bool,
    auto_let_ring: bool,
    auto_brush: bool,
    extend_rhythm: bool,
    twelve_string: bool,
    banjo: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct LyricLine {
    track: usize,
    line: usize,
    from_measure: u16,
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub(crate) struct ChordDiagram {
    track: usize,
    chord: String,
    first_fret: u8,
    /// Frets from string 1 on; null for strings that are not played.
    frets: Vec<Option<i8>>,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Page {
    width: u16,
    height: u16,
    margin_left: u16,
    margin_right: u16,
    margin_top: u16,
    margin_bottom: u16,
    scale: f32,
    /// Texts with placeholders such as `%title%`; only those that are shown.
    texts: Vec<PageText>,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct PageText {
    element: PageElement,
    text: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct EmbeddedFile {
    name: String,
    kind: &'static str,
    bytes: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct SyncPointEntry {
    measure: i32,
    /// Which time the measure plays.
    #[serde(skip_serializing_if = "is_first")]
    pass: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    tempo: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_frame: Option<i64>,
}

/// The layout file next to the song file.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Layout {
    /// Null if there is none.
    pub(crate) file: Option<String>,
    /// Whether the file was made for the current content of the song file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) matches_song_file: Option<bool>,
    #[serde(flatten)]
    pub(crate) hints: LayoutForm,
    /// Why the file cannot be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) problem: Option<String>,
}

fn is_first(pass: &i32) -> bool {
    *pass == 1
}

impl SongOverview {
    pub(crate) fn new(document: &Document, from_measure: usize) -> Self {
        let source = document.source.as_ref();
        let mut changes = read_headers(&document.song);
        changes.retain(|change| change.measure >= from_measure);
        Self {
            file: source.map(|source| source.path.clone()),
            format: source.map(|source| source.format.to_string()),
            unsaved_changes: document.unsaved,
            overview: Overview::new(&document.song),
            metadata: Metadata::new(&document.song),
            measure_changes: changes,
            more_sections: sections_with_content(&document.song, &document.entries),
        }
    }
}

impl SongDetails {
    /// Cuts the lists that may be long, so that the result keeps its limit.
    pub(crate) fn cut(&mut self) {
        let size = serde_json::to_string(self).map_or(0, |json| json.len());
        let mut excess = (size + NOTE_BYTES).saturating_sub(MAX_RESULT_BYTES);
        if size <= MAX_RESULT_BYTES {
            return;
        }
        let notes = &mut self.incomplete;
        if let Some(overview) = &mut self.overview {
            shorten(&mut overview.measure_changes, &mut excess, |next| {
                let from = next.measure;
                notes.push(format!(
                    "measure_changes: continue with from_measure {from}"
                ));
            });
        }
        if let Some(points) = &mut self.sync_points {
            shorten(points, &mut excess, |next| {
                let from = next.measure;
                notes.push(format!("sync_points: continue with from_measure {from}"));
            });
        }
        let by_track = "request one track with the parameter track";
        if let Some(diagrams) = &mut self.chord_diagrams {
            shorten(diagrams, &mut excess, |_| {
                notes.push(format!("chord_diagrams: {by_track}"))
            });
        }
        if let Some(lines) = &mut self.lyrics {
            shorten(lines, &mut excess, |_| {
                notes.push(format!("lyrics: {by_track}"))
            });
        }
        if let Some(settings) = &mut self.notation {
            shorten(settings, &mut excess, |_| {
                notes.push(format!("notation: {by_track}"))
            });
        }
        if let Some(files) = &mut self.embedded_files {
            shorten(files, &mut excess, |_| {
                notes.push("embedded_files: request this section alone".to_owned());
            });
        }
    }
}

/// Removes entries at the end until `excess` bytes are gone, and calls `cut` with the first
/// removed one.
fn shorten<T: Serialize>(entries: &mut Vec<T>, excess: &mut usize, cut: impl FnOnce(&T)) {
    if *excess == 0 || entries.len() < 2 {
        return;
    }
    let sizes: Vec<_> = entries
        .iter()
        .map(|entry| serde_json::to_string(entry).map_or(0, |json| json.len() + 1))
        .collect();
    let mut keep = entries.len();
    while keep > 1 && *excess > 0 {
        keep -= 1;
        *excess = excess.saturating_sub(sizes[keep]);
    }
    cut(&entries[keep]);
    entries.truncate(keep);
}

impl Metadata {
    pub(crate) fn new(song: &Song) -> Self {
        Self {
            subtitle: song.subtitle.clone(),
            album: song.album.clone(),
            words: song.words.clone(),
            music: song.author.clone(),
            copyright: song.copyright.clone(),
            transcriber: song.transcriber.clone(),
            instructions: song.instructions.clone(),
            // Guitar Pro 5 files without notices have an empty one.
            notices: if song.notice.iter().all(|line| line.trim().is_empty()) {
                Vec::new()
            } else {
                song.notice.clone()
            },
            tempo_name: song.tempo_name.clone(),
            tempo_hidden: song.hide_tempo,
        }
    }
}

/// The tracks that a section shows.
fn tracks(song: &Song, only: Option<TrackIndex>) -> impl Iterator<Item = (usize, &Track)> {
    (1..)
        .zip(&song.tracks)
        .filter(move |(number, _)| only.is_none_or(|only| only.0 + 1 == *number))
}

pub(crate) fn mixer(song: &Song, only: Option<TrackIndex>) -> Vec<Mixer> {
    tracks(song, only)
        .map(|(number, track)| {
            let channel = song
                .channels
                .get(track.channel_index)
                .cloned()
                .unwrap_or_default();
            Mixer {
                track: number,
                volume: channel.volume,
                pan: channel.balance,
                chorus: channel.chorus,
                reverb: channel.reverb,
                phaser: channel.phaser,
                tremolo: channel.tremolo,
                mute: track.mute,
                solo: track.solo,
            }
        })
        .collect()
}

pub(crate) fn notation(song: &Song, only: Option<TrackIndex>) -> Vec<Notation> {
    tracks(song, only)
        .map(|(number, track)| {
            let settings = &track.settings;
            Notation {
                track: number,
                short_name: track.short_name.clone(),
                color: color_name(track.color),
                frets: track.fret_count,
                visible: track.visible,
                tablature: settings.tablature,
                standard_notation: settings.notation,
                show_rhythm: settings.show_rhythm,
                show_tuning: track.indicate_tuning,
                diagrams_below: settings.diagram_are_below,
                diagram_list: settings.diagram_list,
                diagrams_in_score: settings.diagram_in_score,
                auto_let_ring: settings.auto_let_ring,
                auto_brush: settings.auto_brush,
                extend_rhythm: settings.extend_rhythmic,
                twelve_string: track.twelve_stringed_guitar_track,
                banjo: track.banjo_track,
            }
        })
        .collect()
}

pub(crate) fn lyrics(song: &Song, only: Option<TrackIndex>) -> Vec<LyricLine> {
    tracks(song, only)
        .flat_map(|(number, track)| {
            track
                .lyrics
                .iter()
                .map(move |(line, from_measure, text)| LyricLine {
                    track: number,
                    line: usize::from(*line) + 1,
                    from_measure: *from_measure,
                    text: text.clone(),
                })
        })
        .collect()
}

/// The different chord diagrams above the beats.
pub(crate) fn chord_diagrams(song: &Song, only: Option<TrackIndex>) -> Vec<ChordDiagram> {
    let mut seen = HashSet::new();
    tracks(song, only)
        .flat_map(|(number, track)| {
            let voices = track.measures.iter().flat_map(|measure| &measure.voices);
            let beats = voices.flat_map(|voice| &voice.beats);
            beats.filter_map(move |beat| {
                let chord = beat.effect.chord.as_ref()?;
                let frets = chord.strings.iter().take(track.strings.len());
                let frets: Vec<_> = frets.map(|&fret| (fret >= 0).then_some(fret)).collect();
                frets.iter().any(Option::is_some).then(|| ChordDiagram {
                    track: number,
                    chord: chord.name.clone(),
                    first_fret: chord.first_fret.unwrap_or(1),
                    frets,
                })
            })
        })
        .filter(|diagram| seen.insert(diagram.clone()))
        .collect()
}

pub(crate) fn page(setup: &PageSetup) -> Page {
    let mut texts = setup.clone();
    Page {
        width: setup.page_size.x,
        height: setup.page_size.y,
        margin_left: setup.page_margin.left,
        margin_right: setup.page_margin.right,
        margin_top: setup.page_margin.top,
        margin_bottom: setup.page_margin.bottom,
        scale: setup.score_size_proportion,
        texts: PageElement::ALL
            .into_iter()
            .filter(|element| element.is_shown(setup))
            .map(|element| PageText {
                element,
                text: element.text(&mut texts).clone(),
            })
            .collect(),
    }
}

pub(crate) fn embedded_files(entries: &[ArchiveEntry]) -> Vec<EmbeddedFile> {
    entries
        .iter()
        .map(|entry| EmbeddedFile {
            name: entry.name.clone(),
            kind: file_kind(&entry.name),
            bytes: entry.bytes.len(),
        })
        .collect()
}

/// The sync points from a measure on.
pub(crate) fn sync_points(song: &Song, from_measure: usize) -> Vec<SyncPointEntry> {
    let points = song.sync_points.iter().map(|point| SyncPointEntry {
        measure: point.bar_index.saturating_add(1),
        pass: point.bar_occurrence.saturating_add(1),
        tempo: point.modified_tempo,
        audio_frame: point.frame_offset,
    });
    points
        .filter(|point| usize::try_from(point.measure).is_ok_and(|measure| measure >= from_measure))
        .collect()
}

/// The sections that hold something beyond the usual settings.
pub(crate) fn sections_with_content(song: &Song, entries: &[ArchiveEntry]) -> Vec<Section> {
    let default_page = PageSetup::default();
    let is_media = |entry: &ArchiveEntry| file_kind(&entry.name) != OTHER_FILE;
    [
        (Section::Lyrics, !lyrics(song, None).is_empty()),
        (
            Section::ChordDiagrams,
            !chord_diagrams(song, None).is_empty(),
        ),
        (
            Section::PageSetup,
            page(&song.page_setup) != page(&default_page),
        ),
        (Section::EmbeddedFiles, entries.iter().any(is_media)),
        (Section::SyncPoints, !song.sync_points.is_empty()),
    ]
    .into_iter()
    .filter_map(|(section, has_content)| has_content.then_some(section))
    .collect()
}
