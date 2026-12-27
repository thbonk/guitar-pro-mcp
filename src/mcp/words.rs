//
//   words.rs
//   guitar_pro_mcp::mcp::words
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

//! Tools for chords and lyrics.

use guitarpro::Song;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GuitarProServer;
use super::blocking::run_blocking;
use super::error::ToolError;
use super::output::reply;
use super::strict::Strict;
use crate::domain::DomainError;
use crate::domain::create::check_range;
use crate::domain::edit::chords::{ChordEdit, NewChord, set_chords};
use crate::domain::edit::edit;
use crate::domain::edit::lyrics::{LINES, NewLine, copy_lyrics, set_lines};
use crate::domain::numbers::{MeasureIndex, TrackIndex};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetChords {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// Chords to place or remove.
    #[serde(default)]
    chords: Vec<ChordParameters>,
    /// First remove all chords of the track.
    #[serde(default)]
    clear: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChordParameters {
    /// Measure number.
    measure: usize,
    /// Number of the beat in the list of read_measures. Default 1.
    beat: Option<usize>,
    /// Default 1.
    voice: Option<usize>,
    /// Root, type and optional bass note, such as "Am", "F#maj7" or "Dm7/A". Without a name, the
    /// chord on this beat is removed.
    name: Option<String>,
    /// Diagram: the fret of each string from string 1 on, 0 for open and null for not played.
    frets: Option<Vec<Option<i8>>>,
    /// First fret that the diagram shows. Default: chosen by the frets.
    first_fret: Option<u8>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetLyrics {
    /// Song id from open_song or create_song.
    song: String,
    /// Track number.
    track: usize,
    /// Lines to set. Lines that are not listed stay as they are.
    lines: Vec<LineParameters>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LineParameters {
    /// Line 1 to 5. Default 1.
    line: Option<u8>,
    /// Words with a hyphen between syllables, such as "Hel-lo world". Each syllable goes to the
    /// next beat with notes. An empty text removes the line.
    text: String,
    /// Measure at which the line starts. Default 1.
    from_measure: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyLyrics {
    /// Song id from open_song or create_song.
    song: String,
    /// Number of the track with the lyrics.
    from: usize,
    /// Numbers of the tracks that get them instead of their own.
    to: Vec<usize>,
}

#[derive(Debug, Serialize)]
struct ChordsSet {
    song: String,
    track: usize,
    placed: usize,
    removed: usize,
}

#[derive(Debug, Serialize)]
struct LyricsSet {
    song: String,
    track: usize,
    /// Number of syllables on beats.
    placed: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct LyricsCopied {
    song: String,
    tracks: Vec<CopiedTo>,
}

/// Numbers of syllables.
#[derive(Debug, Serialize)]
struct CopiedTo {
    track: usize,
    copied: u32,
    /// Share a beat with another syllable.
    joined: u32,
    /// Belong to a measure without beats.
    dropped: u32,
}

#[tool_router(router = word_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Place chord names, with or without a diagram, above beats of a track, or remove them.
    #[tool(annotations(title = "Set chords", read_only_hint = false, destructive_hint = false))]
    async fn set_chords(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<SetChords>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.place_chords(&parameters)).await)
    }

    /// Set or remove lines of lyrics of a track.
    #[tool(annotations(title = "Set lyrics", read_only_hint = false, destructive_hint = false))]
    async fn set_lyrics(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<SetLyrics>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.place_lyrics(&parameters)).await)
    }

    /// Copy the lyrics of a track to other tracks, each syllable to the beat that sounds at the
    /// same time.
    #[tool(annotations(
        title = "Copy lyrics",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn copy_lyrics(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<CopyLyrics>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.project_lyrics(&parameters)).await)
    }
}

impl GuitarProServer {
    fn place_chords(&self, parameters: &SetChords) -> Result<ChordsSet, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let track = TrackIndex::from_number(&document.song, parameters.track)?;
        let edits = parameters.chords.iter().enumerate().map(|(index, chord)| {
            let edit = chord.edit(&document.song);
            edit.map_err(|error| DomainError::Invalid(format!("chords[{index}]: {error}")))
        });
        let edits = edits.collect::<Result<Vec<_>, _>>()?;
        let removed = edit(&mut document, |song| {
            set_chords(song, track, &edits, parameters.clear)
        })?;
        Ok(ChordsSet {
            song: id.to_string(),
            track: parameters.track,
            placed: edits.iter().filter(|edit| edit.chord.is_some()).count(),
            removed,
        })
    }

    fn place_lyrics(&self, parameters: &SetLyrics) -> Result<LyricsSet, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let track = TrackIndex::from_number(&document.song, parameters.track)?;
        let lines = parameters.lines.iter().map(|line| {
            let number = line.line.unwrap_or(1);
            check_range("the line", number, 1..=LINES)?;
            Ok::<_, DomainError>(NewLine {
                line: number - 1,
                from: MeasureIndex::from_number(&document.song, line.from_measure.unwrap_or(1))?,
                text: line.text.clone(),
            })
        });
        let lines = lines.collect::<Result<Vec<_>, _>>()?;
        let (placed, left) = edit(&mut document, |song| {
            Ok(set_lines(&mut song.tracks[track.0], &lines))
        })?;
        let left = lines.iter().zip(left).filter(|(_, left)| *left > 0);
        Ok(LyricsSet {
            song: id.to_string(),
            track: parameters.track,
            placed,
            notes: left
                .map(|(line, left)| {
                    format!("line {}: {left} syllables have no note", line.line + 1)
                })
                .collect(),
        })
    }

    fn project_lyrics(&self, parameters: &CopyLyrics) -> Result<LyricsCopied, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let source = TrackIndex::from_number(&document.song, parameters.from)?;
        let targets = parameters.to.iter();
        let targets = targets.map(|&number| TrackIndex::from_number(&document.song, number));
        let targets = targets.collect::<Result<Vec<_>, _>>()?;
        let stats = edit(&mut document, |song| copy_lyrics(song, source, &targets))?;
        let tracks = parameters.to.iter().zip(stats);
        Ok(LyricsCopied {
            song: id.to_string(),
            tracks: tracks
                .map(|(&track, stats)| CopiedTo {
                    track,
                    copied: stats.copied,
                    joined: stats.merged,
                    dropped: stats.dropped,
                })
                .collect(),
        })
    }
}

impl ChordParameters {
    fn edit(&self, song: &Song) -> Result<ChordEdit, DomainError> {
        let position = |name: &str, number: Option<usize>| {
            number.unwrap_or(1).checked_sub(1).ok_or_else(|| {
                DomainError::Invalid(format!("{name} 0 does not exist; the first one is 1"))
            })
        };
        let name = self.name.as_deref().map(str::trim).unwrap_or_default();
        if name.is_empty() && self.frets.is_some() {
            return Err(DomainError::Invalid(
                "a diagram needs the name of its chord".to_owned(),
            ));
        }
        let diagram = self.frets.clone().map(|frets| (frets, self.first_fret));
        Ok(ChordEdit {
            measure: MeasureIndex::from_number(song, self.measure)?,
            voice: position("voice", self.voice)?,
            beat: position("beat", self.beat)?,
            chord: (!name.is_empty()).then(|| NewChord {
                name: name.to_owned(),
                diagram,
            }),
        })
    }
}
