//
//   saving.rs
//   guitar_pro_mcp::mcp::saving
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

//! The tool that writes songs to files.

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
use crate::domain::save::prepare;
use crate::domain::{DomainError, Loss, Source, content_hash};
use crate::storage::{
    Existing, FileFormat, FileKind, Gp4Version, Gp5Version, StorageError, extension_list,
    read_song, write,
};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveSong {
    /// Song id from open_song or create_song.
    song: String,
    /// Path relative to the workspace. The extension decides the format: .gp3, .gp4, .gp5, .gpx,
    /// .gp, .mscz, .musicxml or .score (JSON). Default: the file the song was opened from.
    path: Option<String>,
    /// Exact version of a .gp4 file ("4.00", "4.06") or .gp5 file ("5.00", "5.10"). Default: the
    /// version of the source, otherwise the newest.
    version: Option<String>,
    /// Replace an existing file.
    #[serde(default)]
    overwrite: bool,
    /// Replace an existing file even if the new one lacks content of the song.
    #[serde(default)]
    accept_losses: bool,
}

#[derive(Debug, Serialize)]
struct Saved {
    song: String,
    path: String,
    format: String,
    bytes: usize,
    unsaved_changes: bool,
    nothing_lost: bool,
    /// Content of the song that the file does not hold.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lost: Vec<Loss>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

#[tool_router(router = saving_tools, vis = "pub(crate)")]
impl GuitarProServer {
    /// Write an open song to a file, also to convert it to another format. The result lists all
    /// content that the format cannot hold. Existing files are only replaced with `overwrite`.
    #[tool(annotations(title = "Save song", read_only_hint = false, destructive_hint = true))]
    async fn save_song(
        &self,
        Parameters(Strict(parameters)): Parameters<Strict<SaveSong>>,
    ) -> Result<CallToolResult, ErrorData> {
        let server = self.clone();
        reply(run_blocking(move || server.save(&parameters)).await)
    }
}

impl GuitarProServer {
    fn save(&self, parameters: &SaveSong) -> Result<Saved, ToolError> {
        let (id, handle) = self.library.get(&parameters.song)?;
        let mut document = handle.lock();
        let source = document.source.clone();
        let path = parameters
            .path
            .as_deref()
            .or(source.as_ref().map(|source| source.path.as_str()))
            .ok_or_else(|| {
                DomainError::Invalid(
                    "the song has no file yet; path says where to save it".to_owned(),
                )
            })?;
        let format = choose_format(path, parameters.version.as_deref(), source.as_ref())?;
        let target = self.workspace.target_file(path)?;
        let path = target.to_string();
        let existing = if !target.absolute().exists() {
            Existing::Refuse
        } else if parameters.overwrite {
            Existing::Replace
        } else {
            return Err(StorageError::Exists { path }.into());
        };
        let prepared = prepare(&document, format)?;
        if existing == Existing::Replace && !prepared.losses.is_empty() && !parameters.accept_losses
        {
            return Err(ToolError::WouldLose {
                path,
                losses: prepared.losses,
            });
        }
        let is_source = source.as_ref().is_none_or(|source| source.path == path);
        if existing == Existing::Replace
            && let Some(source) = source.filter(|source| source.path == path)
            && content_hash(&read_song(&target)?) != source.hash
        {
            return Err(ToolError::SourceChanged { path });
        }
        write(&target, &prepared.bytes, existing)?;
        if is_source {
            document.source = Some(Source {
                path: path.clone(),
                format,
                hash: content_hash(&prepared.bytes),
            });
            document.entries = prepared.entries;
            document.tracks_changed = false;
            if format == FileFormat::Gp {
                // They refer to the backing track, which is not in the file any more.
                document.song.sync_points.clear();
            }
        }
        if is_source || prepared.losses.is_empty() {
            document.unsaved = false;
        }
        let warning = prepared.unchecked.map(|reason| {
            format!("The file could not be checked, so it may lack content: {reason}")
        });
        Ok(Saved {
            song: id.to_string(),
            path,
            format: format.to_string(),
            bytes: prepared.bytes.len(),
            unsaved_changes: document.unsaved,
            nothing_lost: prepared.losses.is_empty() && warning.is_none(),
            lost: prepared.losses,
            warning,
        })
    }
}

/// The format for the extension of `path`, in the requested version or that of the source.
fn choose_format(
    path: &str,
    version: Option<&str>,
    source: Option<&Source>,
) -> Result<FileFormat, DomainError> {
    let Some(kind) = FileKind::from_extension(Path::new(path)) else {
        return Err(DomainError::Invalid(format!(
            "the extension of {path} does not name a format; possible are {}",
            extension_list()
        )));
    };
    let Some(version) = version else {
        let same = source
            .map(|source| source.format)
            .filter(|format| format.kind() == kind);
        return Ok(same.unwrap_or(kind.newest()));
    };
    match (kind, version) {
        (FileKind::Gp4, "4.00") => Ok(FileFormat::Gp4(Gp4Version::V4_00)),
        (FileKind::Gp4, "4.06") => Ok(FileFormat::Gp4(Gp4Version::V4_06)),
        (FileKind::Gp5, "5.00") => Ok(FileFormat::Gp5(Gp5Version::V5_00)),
        (FileKind::Gp5, "5.10") => Ok(FileFormat::Gp5(Gp5Version::V5_10)),
        _ => Err(DomainError::Invalid(format!(
            "{kind} files have no version \"{version}\"; possible are 4.00 and 4.06 for .gp4, and 5.00 and 5.10 for .gp5"
        ))),
    }
}
