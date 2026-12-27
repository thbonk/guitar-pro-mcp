//
//   mod.rs
//   guitar_pro_mcp::mcp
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

//! The MCP server and its tools.

mod analysis;
mod blocking;
mod error;
mod files;
mod measures;
mod output;
mod overview;
mod reading;
mod saving;
mod sections;
mod songs;
mod strict;
mod tracks;
mod words;

use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::{ServerHandler, tool_handler};

use crate::domain::Library;
use crate::storage::{StorageError, Workspace};

/// The MCP server for the song files of one workspace.
#[derive(Clone)]
pub struct GuitarProServer {
    workspace: Arc<Workspace>,
    library: Arc<Library>,
    tool_router: ToolRouter<Self>,
}

/// Why the server cannot start.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct StartError(#[from] StorageError);

impl GuitarProServer {
    /// Creates a server that only uses files in `workspace`.
    ///
    /// # Errors
    ///
    /// Fails if `workspace` is missing or is not a directory.
    pub fn new(workspace: &Path) -> Result<Self, StartError> {
        let mut tools = Self::song_tools()
            + Self::reading_tools()
            + Self::saving_tools()
            + Self::track_tools()
            + Self::measure_tools()
            + Self::word_tools()
            + Self::analysis_tools()
            + Self::file_tools();
        for route in tools.map.values_mut() {
            let schema = Arc::make_mut(&mut route.attr.input_schema);
            schema.values_mut().for_each(remove_number_formats);
        }
        Ok(Self {
            workspace: Arc::new(Workspace::open(workspace)?),
            library: Arc::default(),
            tool_router: tools,
        })
    }
}

/// Removes formats such as `uint8` from a schema. JSON Schema does not know them, and they would
/// take space in the context of every client.
fn remove_number_formats(schema: &mut Value) {
    match schema {
        Value::Object(object) => {
            // A property that is called `format` has a schema and no string.
            if object.get("format").is_some_and(Value::is_string) {
                object.remove("format");
            }
            object.values_mut().for_each(remove_number_formats);
        }
        Value::Array(items) => items.iter_mut().for_each(remove_number_formats),
        _ => {}
    }
}

#[tool_handler(
    router = self.tool_router,
    name = "guitar-pro-mcp",
    instructions = "Reads, creates, edits, analyses and converts Guitar Pro files. Start with open_song or create_song; both return a song id for the other tools. Edits change the song in memory only; save_song writes the file. Tracks, measures, voices, beats and strings are numbered from 1. String 1 is the top line of the tablature, the high E string of a guitar."
)]
impl ServerHandler for GuitarProServer {}
