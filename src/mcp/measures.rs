//
//   measures.rs
//   guitar_pro_mcp::mcp::measures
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

//! Tools that change measures and notes.

use std::collections::BTreeSet;
use std::ops::Range;

use guitarpro::Song;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GuitarProServer;
use super::blocking::run_blocking;
use super::error::ToolError;
use super::output::{MAX_RESULT_BYTES, cut_to_fit, reply};
use super::strict::Strict;
use crate::domain::DomainError;
use crate::domain::edit::edit;
use crate::domain::edit::fingering::add_fingering;
use crate::domain::edit::headers::{HeaderChange, update_headers};
use crate::domain::edit::measures::{Content, insert, remove};
use crate::domain::edit::voices::{MAX_VOICES, VoiceEdit, apply_marks, expand_marks, write_voices};
use crate::domain::music::{BeatForm, HeaderForm, read_headers};
use crate::domain::numbers::{MeasureIndex, TrackIndex, measure_range};

/// The most measures that one call of `write_measures` changes.
const MAX_WRITTEN: usize = 64;
/// Room for everything but the list in a result.
const REST_BYTES: usize = 4_000;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InsertMeasures {
    /// Song id from open_song or create_song.
    song: String,
    /// Insert before this measure. Default: at the end of the song.
    before: Option<usize>,
    /// Number of empty measures, or how often the copied measures are inserted. Default 1.
    count: Option<usize>,
    /// Insert copies of the measures from this one on instead of empty measures.
    copy_from: Option<usize>,
    /// Last measure to copy. Default: only `copy_from`.
    copy_to: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveMeasures {
    /// Song id from open_song or create_song.
    song: String,
    /// First measure to remove.
    from: usize,
    /// Last measure to remove. Default: the first one.
    to: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateMeasures {
    /// Song id from open_song or create_song.
    song: String,
    /// The measures to change.
    changes: Vec<HeaderChange>,
    /// Accept a time signature that existing beats do not fit.
    #[serde(default)]
    allow_incomplete: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteMeasures {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// Voices to replace, in at most 64 measures. Everything else stays as it is.
    measures: Vec<WrittenVoice>,
    /// Accept beats that do not fill the measure exactly.
    #[serde(default)]
    allow_incomplete: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WrittenVoice {
    /// Measure number.
    measure: usize,
    /// Voice 1 to 4. Default 1.
    voice: Option<usize>,
    /// All beats of the voice, in the form of read_measures. An empty list clears the voice.
    beats: Vec<BeatForm>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplySimileMarks {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// First measure. Default 1.
    from: Option<usize>,
    /// Last measure. Default: the last of the song.
    to: Option<usize>,
    /// Replace marks by the notes they stand for instead.
    #[serde(default)]
    expand: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddFingering {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// First measure. Default 1.
    from: Option<usize>,
    /// Last measure. Default: the last of the song.
    to: Option<usize>,
    /// Also replace fingers that are there already.
    #[serde(default)]
    replace: bool,
}

#[derive(Debug, Serialize)]
struct Inserted {
    song: String,
    /// The first and the last new measure.
    inserted: [usize; 2],
    /// Number of measures in the song now.
    measures: usize,
}

#[derive(Debug, Serialize)]
struct Removed {
    song: String,
    /// Number of measures in the song now.
    measures: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Updated {
    song: String,
    /// The measures at which something changes or is marked, as read_song shows them.
    measure_changes: Vec<HeaderForm>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Written {
    song: String,
    track: usize,
    /// Number of voices that were written.
    written: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Marked {
    song: String,
    track: usize,
    /// Measures that got a mark, or notes instead of a mark.
    changed: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Fingered {
    song: String,
    track: usize,
    changed_notes: usize,
}

#[tool_router(router = measure_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Insert empty measures, or copies of existing ones, into all tracks. Empty measures get the
    /// time signature and key of the measure that follows. Copies keep everything except
    /// directions such as "D.S.".
    #[tool(annotations(
        title = "Insert measures",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn insert_measures(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<InsertMeasures>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.insert_bars(&parameters)).await)
    }

    /// Remove measures from all tracks. The tempo, time signature and key of the others stay.
    #[tool(annotations(
        title = "Remove measures",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn remove_measures(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<RemoveMeasures>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.remove_bars(&parameters)).await)
    }

    /// Change time signature, key, tempo, triplet feel, repeats, endings, markers and directions
    /// of measures, for all tracks.
    #[tool(annotations(
        title = "Update measures",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn update_measures(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<UpdateMeasures>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.update_bars(&parameters)).await)
    }

    /// Write the notes of one track: replaces all beats of the given voices. The beats must fill
    /// their measure exactly. Either all measures are written or, after an error, none.
    #[tool(annotations(
        title = "Write measures",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn write_measures(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<WriteMeasures>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.write_bars(parameters)).await)
    }

    /// Replace measures that repeat the one or two measures before them by simile marks, or expand
    /// such marks to notes.
    #[tool(annotations(
        title = "Apply simile marks",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn apply_simile_marks(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ApplySimileMarks>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.mark_bars(&parameters)).await)
    }

    /// Write suggested fingers of the fretting hand into the notes of a track.
    #[tool(annotations(
        title = "Add fingering",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn add_fingering(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<AddFingering>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.finger_bars(&parameters)).await)
    }
}

impl GuitarProServer {
    fn insert_bars(&self, parameters: &InsertMeasures) -> Result<Inserted, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let song = &document.song;
        let position = match parameters.before {
            Some(before) => MeasureIndex::from_number(song, before)?.0,
            None => song.measure_headers.len(),
        };
        let count = parameters.count.unwrap_or(1);
        let content = match (parameters.copy_from, parameters.copy_to) {
            (Some(from), to) => Content::Copies(measure_range(song, from, to)?, count),
            (None, None) => Content::Empty(count),
            (None, Some(_)) => {
                return Err(DomainError::Invalid("copy_to needs copy_from".to_owned()).into());
            }
        };
        let count = edit(&mut document, |song| insert(song, position, &content))?;
        Ok(Inserted {
            song: id.to_string(),
            inserted: [position + 1, position + count],
            measures: document.song.measure_headers.len(),
        })
    }

    fn remove_bars(&self, parameters: &RemoveMeasures) -> Result<Removed, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let range = measure_range(&document.song, parameters.from, parameters.to)?;
        let notes = edit(&mut document, |song| remove(song, range))?;
        Ok(Removed {
            song: id.to_string(),
            measures: document.song.measure_headers.len(),
            notes,
        })
    }

    fn update_bars(&self, parameters: &UpdateMeasures) -> Result<Updated, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        edit(&mut document, |song| {
            let mut changes = parameters.changes.iter();
            changes.try_for_each(|change| update_headers(song, change, parameters.allow_incomplete))
        })?;
        let changes = &parameters.changes;
        let first = changes.iter().map(|change| change.from).min().unwrap_or(1);
        let last = changes
            .iter()
            .map(|change| change.to.unwrap_or(change.from))
            .max();
        // The measure after the last one shows whether the former values return there.
        let affected = first..=last.map_or(first, |last| last + 1);
        let mut measure_changes = read_headers(&document.song);
        measure_changes.retain(|header| affected.contains(&header.measure));
        let mut notes = Vec::new();
        if cut_to_fit(&mut measure_changes, MAX_RESULT_BYTES - REST_BYTES) {
            notes.push("not all measures are shown; read_song shows them".to_owned());
        }
        Ok(Updated {
            song: id.to_string(),
            measure_changes,
            notes,
        })
    }

    fn write_bars(&self, parameters: WriteMeasures) -> Result<Written, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let track = TrackIndex::from_number(&document.song, parameters.track)?;
        let written = parameters.measures.len();
        let edits = parameters.measures.into_iter().map(|voice| {
            let number = voice.voice.unwrap_or(1);
            if !(1..=MAX_VOICES).contains(&number) {
                return Err(DomainError::Invalid(format!(
                    "the voice must be 1 to {MAX_VOICES}, not {number}"
                )));
            }
            Ok(VoiceEdit {
                measure: MeasureIndex::from_number(&document.song, voice.measure)?,
                voice: number - 1,
                beats: voice.beats,
            })
        });
        let edits = edits.collect::<Result<Vec<_>, _>>()?;
        let measures: BTreeSet<_> = edits.iter().map(|edit| edit.measure).collect();
        if measures.len() > MAX_WRITTEN {
            return Err(DomainError::Invalid(format!(
                "one call can write at most {MAX_WRITTEN} measures, not {}",
                measures.len()
            ))
            .into());
        }
        let notes = edit(&mut document, |song| {
            write_voices(song, track, edits, parameters.allow_incomplete)
        })?;
        Ok(Written {
            song: id.to_string(),
            track: parameters.track,
            written,
            notes,
        })
    }

    fn mark_bars(&self, parameters: &ApplySimileMarks) -> Result<Marked, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let track = TrackIndex::from_number(&document.song, parameters.track)?;
        let range = part(&document.song, parameters.from, parameters.to)?;
        let (changed, groups_of_four) = edit(&mut document, |song| {
            Ok(if parameters.expand {
                (expand_marks(&mut song.tracks[track.0], &range), Vec::new())
            } else {
                apply_marks(song, track, &range)
            })
        })?;
        let groups: Vec<_> = groups_of_four
            .iter()
            .map(|&bar| MeasureIndex(bar).to_string())
            .collect();
        let note = format!(
            "four measures repeat the four before them, for which Guitar Pro has no mark, from measure {}",
            groups.join(", ")
        );
        Ok(Marked {
            song: id.to_string(),
            track: parameters.track,
            changed: changed.into_iter().map(|bar| bar + 1).collect(),
            notes: if groups.is_empty() {
                Vec::new()
            } else {
                vec![note]
            },
        })
    }

    fn finger_bars(&self, parameters: &AddFingering) -> Result<Fingered, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let track = TrackIndex::from_number(&document.song, parameters.track)?;
        let range = part(&document.song, parameters.from, parameters.to)?;
        let changed_notes = edit(&mut document, |song| {
            add_fingering(song, track, &range, parameters.replace)
        })?;
        Ok(Fingered {
            song: id.to_string(),
            track: parameters.track,
            changed_notes,
        })
    }
}

/// The zero-based measures of a part of a song, by default of the whole song.
fn part(song: &Song, from: Option<usize>, to: Option<usize>) -> Result<Range<usize>, DomainError> {
    measure_range(
        song,
        from.unwrap_or(1),
        Some(to.unwrap_or(song.measure_headers.len())),
    )
}
