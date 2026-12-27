//
//   reading.rs
//   guitar_pro_mcp::mcp::reading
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

//! Tools that show the content of a song.

use guitarpro::{Measure, Track};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GuitarProServer;
use super::blocking::run_blocking;
use super::error::ToolError;
use super::files::layout_path;
use super::output::{MAX_RESULT_BYTES, cut_to_fit, reply};
use super::sections::{self, Layout, Section, SongDetails, SongOverview};
use super::strict::Strict;
use crate::domain::layout::read_layout;
use crate::domain::music::{BeatForm, is_silent, read_voice, show_pitches};
use crate::domain::numbers::{MeasureIndex, TrackIndex};
use crate::domain::{Document, DomainError};
use crate::storage::{read, read_song};

/// The most measures of one call of `read_measures`.
const MAX_MEASURES: usize = 32;
/// Measures that `read_measures` returns without `count`.
const DEFAULT_MEASURES: usize = 8;
/// The largest layout file that is read.
const MAX_LAYOUT_BYTES: u64 = 1024 * 1024;
/// Room for everything but the entries in a result.
const REST_BYTES: usize = 500;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadSong {
    /// Song id from open_song or create_song.
    song: String,
    /// Return these details instead of the overview.
    #[serde(default)]
    sections: Vec<Section>,
    /// Only details of this track.
    track: Option<usize>,
    /// Continue lists of measures at this measure.
    from_measure: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadMeasures {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// First measure. Default 1.
    from: Option<usize>,
    /// Number of measures, 1 to 32. Default 8.
    count: Option<usize>,
    /// Also show the pitch of each note.
    #[serde(default)]
    pitches: bool,
}

#[derive(Debug, Serialize)]
struct Measures {
    track: usize,
    measures: Vec<VoiceEntry>,
    /// The song has no more measures after these.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    end_of_song: bool,
    /// The result was too long; the rest starts here.
    #[serde(skip_serializing_if = "Option::is_none")]
    incomplete_continue_from: Option<usize>,
}

/// A voice of a measure, or a whole measure without notes.
#[derive(Debug, Serialize)]
struct VoiceEntry {
    measure: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    beats: Option<Vec<BeatForm>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    rest: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    simile_mark: Option<String>,
}

#[tool_router(router = reading_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Show an open song: metadata, tracks with tuning, and the measures at which time signature,
    /// key or tempo change or that carry repeats, endings, markers or directions. `sections`
    /// returns details instead; the overview names those with content.
    #[tool(annotations(title = "Read song", read_only_hint = true))]
    async fn read_song(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ReadSong>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.details(&parameters)).await)
    }

    /// Read the notes of one track, measure by measure and voice by voice. Attributes with their
    /// usual value are left out. The beats can be changed and passed to write_measures.
    #[tool(annotations(title = "Read measures", read_only_hint = true))]
    async fn read_measures(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ReadMeasures>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.measures(&parameters)).await)
    }
}

impl GuitarProServer {
    fn details(&self, parameters: &ReadSong) -> Result<SongDetails, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let track = match parameters.track {
            Some(track) => Some(TrackIndex::from_number(song, track)?),
            None => None,
        };
        let from = parameters.from_measure.unwrap_or(1);
        MeasureIndex::from_number(song, from)?;
        let mut details = SongDetails {
            song: id.to_string(),
            ..SongDetails::default()
        };
        if parameters.sections.is_empty() {
            let mut overview = SongOverview::new(&document, from);
            if self.layout_section(&document)?.file.is_some() {
                overview.more_sections.push(Section::Layout);
            }
            details.overview = Some(overview);
        }
        for section in &parameters.sections {
            match section {
                Section::Mixer => details.mixer = Some(sections::mixer(song, track)),
                Section::Notation => details.notation = Some(sections::notation(song, track)),
                Section::Lyrics => details.lyrics = Some(sections::lyrics(song, track)),
                Section::ChordDiagrams => {
                    details.chord_diagrams = Some(sections::chord_diagrams(song, track));
                }
                Section::PageSetup => details.page_setup = Some(sections::page(&song.page_setup)),
                Section::EmbeddedFiles => {
                    details.embedded_files = Some(sections::embedded_files(&document.entries));
                }
                Section::Layout => details.layout = Some(self.layout_section(&document)?),
                Section::SyncPoints => {
                    details.sync_points = Some(sections::sync_points(song, from))
                }
            }
        }
        details.cut();
        Ok(details)
    }

    /// The layout file next to the file of a song.
    fn layout_section(&self, document: &Document) -> Result<Layout, ToolError> {
        let Some(source) = &document.source else {
            return Ok(Layout::default());
        };
        let path = layout_path(&source.path);
        let Ok(file) = self.workspace.existing_file(&path) else {
            return Ok(Layout::default());
        };
        let bytes = read(&file, MAX_LAYOUT_BYTES)?;
        let song_bytes = read_song(&self.workspace.existing_file(&source.path)?)?;
        let mut layout = Layout {
            file: Some(path),
            ..Layout::default()
        };
        match read_layout(&bytes, &song_bytes) {
            Ok((hints, matches)) => {
                layout.hints = hints;
                layout.matches_song_file = Some(matches);
            }
            Err(error) => layout.problem = Some(error.to_string()),
        }
        Ok(layout)
    }

    fn measures(&self, parameters: &ReadMeasures) -> Result<Measures, ToolError> {
        let (_, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let track = &song.tracks[TrackIndex::from_number(song, parameters.track)?.0];
        let first = MeasureIndex::from_number(song, parameters.from.unwrap_or(1))?.0;
        let count = parameters.count.unwrap_or(DEFAULT_MEASURES);
        if !(1..=MAX_MEASURES).contains(&count) {
            return Err(DomainError::Invalid(format!(
                "count must be 1 to {MAX_MEASURES}, not {count}"
            ))
            .into());
        }
        let range = track.measures.iter().enumerate().skip(first).take(count);
        let mut measures: Vec<_> = range
            .map(|(index, measure)| voices(index + 1, measure, track, parameters.pitches))
            .collect();
        let requested = measures.len();
        let cut = cut_to_fit(&mut measures, MAX_RESULT_BYTES - REST_BYTES);
        Ok(Measures {
            track: parameters.track,
            end_of_song: !cut && first + requested == track.measures.len(),
            incomplete_continue_from: cut.then_some(first + measures.len() + 1),
            measures: measures.into_iter().flatten().collect(),
        })
    }
}

/// The entries of a measure: one for each voice with content, otherwise a single one.
fn voices(number: usize, measure: &Measure, track: &Track, pitches: bool) -> Vec<VoiceEntry> {
    let entry = VoiceEntry {
        measure: number,
        voice: None,
        beats: None,
        rest: false,
        simile_mark: measure.simile_mark.clone(),
    };
    if entry.simile_mark.is_some() {
        return vec![entry];
    }
    let voices = (1..).zip(&measure.voices).map(|(voice, content)| {
        let mut beats = read_voice(content, track.percussion_track);
        if pitches {
            show_pitches(&mut beats, track);
        }
        (voice, beats)
    });
    let voices: Vec<_> = voices.filter(|(_, beats)| !beats.is_empty()).collect();
    if voices.iter().all(|(_, beats)| is_silent(beats)) {
        return vec![VoiceEntry {
            rest: true,
            ..entry
        }];
    }
    let entries = voices.into_iter().map(|(voice, beats)| VoiceEntry {
        measure: number,
        voice: Some(voice),
        beats: Some(beats),
        rest: false,
        simile_mark: None,
    });
    entries.collect()
}
