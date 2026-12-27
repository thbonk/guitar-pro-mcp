//
//   songs.rs
//   guitar_pro_mcp::mcp::songs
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

//! Tools that list, open, create and close songs.

use guitarpro::KeySignature;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GuitarProServer;
use super::blocking::run_blocking;
use super::error::ToolError;
use super::output::{MAX_RESULT_BYTES, cut_to_fit, reply};
use super::overview::Overview;
use super::strict::Strict;
use crate::domain::create::{NewSong, NewTrack, check_tempo, create_song, parse_time_signature};
use crate::domain::names::{
    Instrument, parse_color, parse_instrument, parse_key, parse_pitch, parse_tuning,
};
use crate::domain::{Document, DomainError, SongId};
use crate::storage::{find_songs, read_song};

/// The most files that `list_songs` shows.
const MAX_FILES: usize = 200;
/// After this many files and folders, the search for songs ends.
const MAX_ENTRIES: usize = 100_000;
/// Room for everything but the entries in the result of `list_songs`.
const NOTE_BYTES: usize = 500;
const DEFAULT_INSTRUMENT: Instrument = Instrument::Program(25);

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListSongs {
    /// Only files in this folder of the workspace and its subfolders.
    folder: Option<String>,
    /// Only files whose name contains this text, in upper or lower case.
    name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenSong {
    /// Path of the file, relative to the workspace.
    path: String,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSong {
    /// Title of the song.
    title: Option<String>,
    /// Name of the artist.
    artist: Option<String>,
    /// Quarter notes per minute, 1 to 999. Default 120.
    tempo: Option<i64>,
    /// Such as "3/4". Default "4/4".
    time_signature: Option<String>,
    /// Such as "G major" or "F# minor". Default "C major".
    key: Option<String>,
    /// Number of empty measures. Default 4.
    measures: Option<usize>,
    /// The tracks. Default: one guitar in standard tuning.
    tracks: Option<Vec<TrackParameters>>,
}

/// A new track.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackParameters {
    /// Name of the track.
    name: String,
    /// General MIDI name such as "Clean Guitar" or "Fingered Bass", program number "0" to "127",
    /// or "percussion". Default "Steel String Guitar".
    instrument: Option<String>,
    /// Default: standard tuning of a guitar, or of a bass for bass instruments.
    tuning: Option<Tuning>,
    /// Fret of the capo. Default 0.
    capo: Option<u8>,
    /// Number of frets. Default 24.
    frets: Option<u8>,
    /// Colour such as "#ff0000".
    color: Option<String>,
    /// 0 to 127. Default 104.
    volume: Option<u8>,
    /// 0 (left) to 127 (right). Default 64.
    pan: Option<u8>,
}

/// Name of a common tuning such as "guitar drop D", or the pitches of the open strings from
/// string 1 on, such as ["G2", "D2", "A1", "E1"].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(
    untagged,
    expecting = "expected the name of a tuning or a list of pitches"
)]
pub(crate) enum Tuning {
    Name(String),
    Pitches(Vec<String>),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CloseSong {
    /// Song id from open_song or create_song.
    song: String,
    /// Close the song even if it has unsaved changes, which are lost.
    discard: Option<bool>,
}

#[derive(Debug, Serialize)]
struct SongList {
    open: Vec<OpenEntry>,
    files: Vec<FileEntry>,
    /// Number of files that match, if not all are shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    matching_files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[derive(Debug, Serialize)]
struct OpenEntry {
    song: String,
    title: String,
    source: Option<String>,
    unsaved_changes: bool,
}

#[derive(Debug, Serialize)]
struct FileEntry {
    path: String,
    format: String,
    bytes: u64,
}

#[derive(Debug, Serialize)]
struct Opened {
    song: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    already_open: Option<bool>,
    unsaved_changes: bool,
    #[serde(flatten)]
    overview: Overview,
    /// Content of the file that could not be taken over.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_imported: Vec<Lost>,
}

#[derive(Debug, Serialize)]
struct Lost {
    what: String,
    count: u32,
}

#[derive(Debug, Serialize)]
struct Closed {
    closed: String,
}

#[tool_router(router = song_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// List the song files in the workspace and the songs that are open, with their unsaved
    /// changes.
    #[tool(annotations(title = "List songs", read_only_hint = true))]
    async fn list_songs(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ListSongs>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.song_list(&parameters)).await)
    }

    /// Open a Guitar Pro (.gp3, .gp4, .gp5, .gpx, .gp), MuseScore (.mscz), MusicXML or score JSON
    /// file. Returns the song id that the other tools need, and an overview.
    #[tool(annotations(title = "Open song", read_only_hint = true))]
    async fn open_song(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<OpenSong>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        let path = parameters.path.clone();
        let outcome = run_blocking(move || server.open(&parameters.path)).await;
        reply(outcome.map_err(|error| error.for_file(&path)))
    }

    /// Create a song in memory. Without parameters it has one guitar and 4 empty measures in 4/4
    /// at 120 beats per minute. save_song writes it to a file.
    #[tool(annotations(
        title = "Create song",
        read_only_hint = false,
        destructive_hint = false
    ))]
    async fn create_song(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<CreateSong>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.create(parameters)).await)
    }

    /// Close an open song and forget its unsaved changes if `discard` is set.
    #[tool(annotations(title = "Close song", read_only_hint = false, destructive_hint = true))]
    async fn close_song(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<CloseSong>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        let close = move || {
            let discard = parameters.discard.unwrap_or(false);
            server.library.close(&parameters.song, discard)?;
            Ok(Closed {
                closed: parameters.song,
            })
        };
        reply(run_blocking(close).await)
    }
}

impl GuitarProServer {
    fn song_list(&self, parameters: &ListSongs) -> Result<SongList, ToolError> {
        let folder = self
            .workspace
            .folder(parameters.folder.as_deref().unwrap_or("."))?;
        let listing = find_songs(
            &self.workspace,
            &folder,
            parameters.name.as_deref(),
            MAX_ENTRIES,
        )?;
        let open: Vec<_> = self
            .library
            .list()
            .into_iter()
            .map(|(id, handle)| {
                let document = handle.lock();
                OpenEntry {
                    song: id.to_string(),
                    title: document.song.name.clone(),
                    source: document.source.as_ref().map(|source| source.path.clone()),
                    unsaved_changes: document.unsaved,
                }
            })
            .collect();
        let matching = listing.files.len();
        let mut files: Vec<_> = listing
            .files
            .into_iter()
            .take(MAX_FILES)
            .map(|file| FileEntry {
                path: file.path,
                format: file.kind.to_string(),
                bytes: file.bytes,
            })
            .collect();
        let used = serde_json::to_string(&open).map_or(0, |json| json.len());
        cut_to_fit(
            &mut files,
            MAX_RESULT_BYTES.saturating_sub(used + NOTE_BYTES),
        );
        let mut notes = Vec::new();
        if files.len() < matching {
            notes.push("Not all files are shown; folder and name narrow the search.");
        }
        if listing.incomplete {
            notes.push("The workspace has too many files to search all of them; folder narrows the search.");
        }
        Ok(SongList {
            open,
            matching_files: (files.len() < matching).then_some(matching),
            files,
            note: (!notes.is_empty()).then(|| notes.join(" ")),
        })
    }

    fn open(&self, path: &str) -> Result<Opened, ToolError> {
        let file = self.workspace.existing_file(path)?;
        let source = file.to_string();
        if let Some((id, handle)) = self.library.find_source(&source) {
            let mut opened = Opened::new(id, &handle.lock());
            opened.already_open = Some(true);
            return Ok(opened);
        }
        let (document, losses) = Document::read(&source, &read_song(&file)?)?;
        let (id, handle) = self.library.insert(document)?;
        let mut opened = Opened::new(id, &handle.lock());
        let lost = losses.iter().map(|(what, count)| Lost {
            what: what.to_owned(),
            count,
        });
        opened.not_imported = lost.collect();
        Ok(opened)
    }

    fn create(&self, parameters: CreateSong) -> Result<Opened, ToolError> {
        let tracks = match parameters.tracks {
            Some(tracks) => tracks
                .into_iter()
                .map(TrackParameters::into_track)
                .collect::<Result<_, _>>()?,
            None => vec![NewTrack::new("Guitar".to_owned(), DEFAULT_INSTRUMENT)],
        };
        let song = create_song(&NewSong {
            title: parameters.title.unwrap_or_default(),
            artist: parameters.artist.unwrap_or_default(),
            tempo: check_tempo(parameters.tempo.unwrap_or(120))?,
            time_signature: parse_time_signature(
                parameters.time_signature.as_deref().unwrap_or("4/4"),
            )?,
            key: match &parameters.key {
                Some(key) => parse_key(key)?,
                None => KeySignature::default(),
            },
            measures: parameters.measures.unwrap_or(4),
            tracks,
        })?;
        let (id, handle) = self.library.insert(Document::new(song))?;
        Ok(Opened::new(id, &handle.lock()))
    }
}

impl Opened {
    fn new(id: SongId, document: &Document) -> Self {
        Self {
            song: id.to_string(),
            format: document
                .source
                .as_ref()
                .map(|source| source.format.to_string()),
            already_open: None,
            unsaved_changes: document.unsaved,
            overview: Overview::new(&document.song),
            not_imported: Vec::new(),
        }
    }
}

impl TrackParameters {
    pub(crate) fn into_track(self) -> Result<NewTrack, DomainError> {
        let instrument = match &self.instrument {
            Some(name) => parse_instrument(name)?,
            None => DEFAULT_INSTRUMENT,
        };
        let default = NewTrack::new(self.name, instrument);
        Ok(NewTrack {
            tuning: self.tuning.map(|tuning| tuning.pitches()).transpose()?,
            capo: self.capo.unwrap_or(default.capo),
            frets: self.frets.unwrap_or(default.frets),
            color: match &self.color {
                Some(color) => parse_color(color)?,
                None => default.color,
            },
            volume: self.volume.unwrap_or(default.volume),
            pan: self.pan.unwrap_or(default.pan),
            ..default
        })
    }
}

impl Tuning {
    pub(crate) fn pitches(&self) -> Result<Vec<i8>, DomainError> {
        match self {
            Self::Name(name) => parse_tuning(name),
            Self::Pitches(pitches) => pitches.iter().map(|pitch| parse_pitch(pitch)).collect(),
        }
    }
}
