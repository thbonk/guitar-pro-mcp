//
//   files.rs
//   guitar_pro_mcp::mcp::files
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

//! Tools that write other files than songs, or change song files without opening them.

use std::collections::BTreeMap;
use std::path::Path;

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
use crate::domain::layout::{EXTENSION, LayoutForm, write_layout};
use crate::domain::midi::{MidiOptions, to_midi};
use crate::domain::numbers::TrackIndex;
use crate::domain::{DomainError, content_hash};
use crate::storage::{
    Existing, Metadata, StorageError, WorkspacePath, change_metadata, read_song, write,
};

/// The most names in an error message.
const MAX_NAMES: usize = 40;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportMidi {
    /// Song id from open_song or create_song.
    song: String,
    /// Path relative to the workspace, ending in .mid or .midi.
    path: String,
    /// Numbers of the tracks to export. Default: all.
    #[serde(default)]
    tracks: Vec<usize>,
    /// Default true.
    lyrics: Option<bool>,
    /// Semitones by which all notes except drums move, -36 to 36.
    #[serde(default)]
    transpose: i8,
    /// Volume and pan of single tracks instead of those of the song.
    #[serde(default)]
    mix: Vec<TrackMix>,
    /// Replace an existing file.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackMix {
    /// Track number.
    track: usize,
    /// 0 to 127.
    volume: Option<u8>,
    /// 0 is left, 64 the centre, 127 right.
    pan: Option<u8>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateFileMetadata {
    /// Path of a Guitar Pro or MuseScore file relative to the workspace.
    path: String,
    /// An empty text removes the old one, here and in the other fields.
    title: Option<String>,
    /// Not shown for every song.
    subtitle: Option<String>,
    /// Performer.
    artist: Option<String>,
    /// Album title.
    album: Option<String>,
    /// Composer.
    music: Option<String>,
    /// Lyricist.
    words: Option<String>,
    /// Copyright notice.
    copyright: Option<String>,
    /// Who wrote the tablature.
    transcriber: Option<String>,
    /// How to play the song.
    instructions: Option<String>,
    /// Lines of the comment.
    notices: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExtractAttachment {
    /// Song id from open_song.
    song: String,
    /// Name from the section embedded_files of read_song.
    name: String,
    /// Where to write the file, relative to the workspace.
    path: String,
    /// Replace an existing file.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteLayout {
    /// Song id from open_song or create_song.
    song: String,
    /// The display hints. They replace all hints of an existing layout file.
    layout: LayoutForm,
    /// Replace an existing layout file.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, Serialize)]
struct Written {
    path: String,
    bytes: usize,
}

#[derive(Debug, Serialize)]
struct MetadataChanged {
    path: String,
    fields: BTreeMap<&'static str, Change>,
}

#[derive(Debug, Serialize)]
struct Change {
    old: String,
    new: String,
}

#[tool_router(router = file_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Write an open song as a MIDI file, with all repeats and jumps played. The options do not
    /// change the song.
    #[tool(annotations(title = "Export MIDI", read_only_hint = false, destructive_hint = true))]
    async fn export_midi(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ExportMidi>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.midi(&parameters)).await)
    }

    /// Change title, artist and other texts directly in a song file that is not open. Everything
    /// else in the file stays as it is, also a backing track.
    #[tool(annotations(
        title = "Update file metadata",
        read_only_hint = false,
        destructive_hint = true
    ))]
    async fn update_file_metadata(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<UpdateFileMetadata>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.metadata(&parameters)).await)
    }

    /// Write a file that is embedded in an open song to the workspace, such as its backing track.
    #[tool(annotations(
        title = "Extract attachment",
        read_only_hint = false,
        destructive_hint = true
    ))]
    async fn extract_attachment(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<ExtractAttachment>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.attachment(&parameters)).await)
    }

    /// Write display hints for a saved song to a .msorlayout file next to it. They belong to
    /// exactly this version of the song file. Guitar Pro does not read them.
    #[tool(annotations(
        title = "Write layout",
        read_only_hint = false,
        destructive_hint = true
    ))]
    async fn write_layout(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<WriteLayout>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.layout(&parameters)).await)
    }
}

impl GuitarProServer {
    fn midi(&self, parameters: &ExportMidi) -> Result<Written, ToolError> {
        let extension = Path::new(&parameters.path).extension();
        let extension = extension.map(|extension| extension.to_ascii_lowercase());
        if !extension.is_some_and(|extension| extension == "mid" || extension == "midi") {
            return Err(DomainError::Invalid(format!(
                "{} must end in .mid or .midi",
                parameters.path
            ))
            .into());
        }
        let (target, existing) = self.new_file(&parameters.path, parameters.overwrite)?;
        let (_, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let song = &document.song;
        let tracks = parameters.tracks.iter();
        let tracks = tracks.map(|&track| TrackIndex::from_number(song, track));
        let mix = parameters.mix.iter().map(|mix| {
            let track = TrackIndex::from_number(song, mix.track)?;
            Ok((track, mix.volume, mix.pan))
        });
        let options = MidiOptions {
            tracks: tracks.collect::<Result<_, _>>()?,
            lyrics: parameters.lyrics.unwrap_or(true),
            transpose: parameters.transpose,
            mix: mix.collect::<Result<_, DomainError>>()?,
        };
        create(&target, &to_midi(song, &options)?, existing)
    }

    fn metadata(&self, parameters: &UpdateFileMetadata) -> Result<MetadataChanged, ToolError> {
        let file = self.workspace.existing_file(&parameters.path)?;
        let path = file.to_string();
        if let Some((id, _)) = self.library.find_source(&path) {
            return Err(DomainError::Invalid(format!(
                "{path} is open as {id}. Change it with update_song, or close it with close_song first"
            ))
            .into());
        }
        let changes = parameters.changes();
        if changes.is_empty() {
            return Err(
                DomainError::Invalid("give at least one field to change".to_owned()).into(),
            );
        }
        let bytes = read_song(&file)?;
        let changed = change_metadata(&bytes, &changes).map_err(DomainError::from);
        let (changed, mut old, new) =
            changed.map_err(|error| ToolError::from(error).for_file(&path))?;
        if changed != bytes {
            write(&file, &changed, Existing::Replace)?;
        }
        let fields = new.into_iter().map(|(name, new)| {
            let old = old.remove(name).unwrap_or_default();
            (name, Change { old, new })
        });
        Ok(MetadataChanged {
            fields: fields.collect(),
            path,
        })
    }

    fn attachment(&self, parameters: &ExtractAttachment) -> Result<Written, ToolError> {
        let (_, handle) = self.library.get(&parameters.song)?;
        let entries = handle.lock().entries.clone();
        let Some(entry) = entries.iter().find(|entry| entry.name == parameters.name) else {
            let names = entries.iter().take(MAX_NAMES);
            let names: Vec<_> = names.map(|entry| entry.name.as_str()).collect();
            return Err(DomainError::Invalid(if names.is_empty() {
                "the song has no embedded files".to_owned()
            } else {
                format!(
                    "the song has no embedded file \"{}\"; it has {}",
                    parameters.name,
                    names.join(", ")
                )
            })
            .into());
        };
        let (target, existing) = self.new_file(&parameters.path, parameters.overwrite)?;
        create(&target, &entry.bytes, existing)
    }

    fn layout(&self, parameters: &WriteLayout) -> Result<Written, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let document = handle.lock();
        let Some(source) = &document.source else {
            return Err(DomainError::Invalid(
                "the song has no file yet; save it with save_song first".to_owned(),
            )
            .into());
        };
        if document.unsaved {
            return Err(DomainError::UnsavedChanges { id: id.to_string() }.into());
        }
        let song_bytes = read_song(&self.workspace.existing_file(&source.path)?)?;
        if content_hash(&song_bytes) != source.hash {
            return Err(ToolError::SourceChanged {
                path: source.path.clone(),
            });
        }
        let bytes = write_layout(&document.song, &song_bytes, &parameters.layout)?;
        let (target, existing) = self.new_file(&layout_path(&source.path), parameters.overwrite)?;
        create(&target, &bytes, existing)
    }
}

impl GuitarProServer {
    /// Checks the path of a file to write. An existing file needs `overwrite`.
    fn new_file(
        &self,
        path: &str,
        overwrite: bool,
    ) -> Result<(WorkspacePath, Existing), StorageError> {
        let target = self.workspace.target_file(path)?;
        if overwrite {
            return Ok((target, Existing::Replace));
        }
        if target.absolute().exists() {
            return Err(StorageError::Exists {
                path: target.to_string(),
            });
        }
        Ok((target, Existing::Refuse))
    }
}

fn create(target: &WorkspacePath, bytes: &[u8], existing: Existing) -> Result<Written, ToolError> {
    write(target, bytes, existing)?;
    Ok(Written {
        path: target.to_string(),
        bytes: bytes.len(),
    })
}

/// The path of the layout file for a song file.
pub(super) fn layout_path(song: &str) -> String {
    let path = Path::new(song).with_extension(EXTENSION);
    path.to_string_lossy().into_owned()
}

impl UpdateFileMetadata {
    fn changes(&self) -> Metadata {
        let notices = self.notices.as_ref().map(|lines| lines.join("\n"));
        let fields = [
            ("title", &self.title),
            ("subtitle", &self.subtitle),
            ("artist", &self.artist),
            ("album", &self.album),
            ("music", &self.music),
            ("words", &self.words),
            ("copyright", &self.copyright),
            ("transcriber", &self.transcriber),
            ("instructions", &self.instructions),
            ("notices", &notices),
        ];
        let given = fields.into_iter();
        given
            .filter_map(|(name, text)| Some((name, text.clone()?)))
            .collect()
    }
}
