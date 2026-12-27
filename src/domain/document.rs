//
//   document.rs
//   guitar_pro_mcp::domain::document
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

//! An open song.

use std::hash::{DefaultHasher, Hash, Hasher};

use guitarpro::Song;
use guitarpro::convert::loss::LossReport;

use super::DomainError;
use super::normal::normalize;
use crate::storage::{ArchiveEntry, CodecError, FileFormat, decode};

/// The file a song was read from or last saved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    /// The path relative to the workspace.
    pub(crate) path: String,
    pub(crate) format: FileFormat,
    /// Tells whether another program changed the file since.
    pub(crate) hash: u64,
}

/// An open song in normal form.
#[derive(Debug)]
pub(crate) struct Document {
    pub(crate) song: Song,
    /// `None` for a new song that has not been saved yet.
    pub(crate) source: Option<Source>,
    /// The files in the archive of the source, other than the score.
    pub(crate) entries: Vec<ArchiveEntry>,
    pub(crate) unsaved: bool,
    /// Whether tracks were added, removed or moved since the song was opened.
    pub(crate) tracks_changed: bool,
}

impl Document {
    /// A new song without a file.
    pub(crate) fn new(song: Song) -> Self {
        Self {
            song,
            source: None,
            entries: Vec::new(),
            unsaved: true,
            tracks_changed: false,
        }
    }

    /// Reads a song from the content of the file at `path`. Also returns what could not be taken
    /// over. May panic on damaged files.
    ///
    /// # Errors
    ///
    /// Fails if the content is not a song the server can read.
    pub(crate) fn read(path: &str, bytes: &[u8]) -> Result<(Self, LossReport), DomainError> {
        let mut decoded = decode(bytes)?;
        let format = decoded.format;
        if decoded.song.tracks.is_empty() || decoded.song.measure_headers.is_empty() {
            return Err(DomainError::Codec(CodecError::Damaged {
                format: format.kind(),
                reason: "it has no tracks or no measures".to_owned(),
            }));
        }
        normalize(&mut decoded.song, format.kind());
        let document = Self {
            song: decoded.song,
            source: Some(Source {
                path: path.to_owned(),
                format,
                hash: content_hash(bytes),
            }),
            entries: decoded.entries,
            unsaved: false,
            tracks_changed: false,
        };
        Ok((document, decoded.losses))
    }
}

/// A hash that is the same for the same content while the server runs.
pub(crate) fn content_hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::encode;
    use crate::test_songs;

    #[test]
    fn a_new_song_has_unsaved_changes_and_no_source() {
        let document = Document::new(test_songs::band());
        assert!(document.unsaved);
        assert_eq!(document.source, None);
    }

    #[test]
    fn reads_a_song_with_its_source_and_entries() {
        let entry = ArchiveEntry::new("VERSION", b"7.0".as_slice());
        let entries = std::slice::from_ref(&entry);
        let bytes = encode(&test_songs::band(), FileFormat::Gp, entries)
            .unwrap()
            .bytes;
        let (document, losses) = Document::read("live/a.gp", &bytes).unwrap();
        assert!(!document.unsaved);
        assert!(losses.is_empty());
        assert_eq!(document.entries, [entry]);
        let source = document.source.unwrap();
        assert_eq!(source.path, "live/a.gp");
        assert_eq!(source.format, FileFormat::Gp);
        assert_eq!(source.hash, content_hash(&bytes));
        assert_ne!(source.hash, content_hash(&bytes[1..]));
        assert_eq!(
            document.song.measure_headers[1].start,
            960 * 5,
            "normal form"
        );
    }

    #[test]
    fn refuses_a_song_without_tracks_or_measures() {
        let mut song = test_songs::band();
        song.tracks.clear();
        let score = guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score(&song).score;
        let error = Document::read("a.score", &serde_json::to_vec(&score).unwrap()).unwrap_err();
        assert!(error.to_string().contains("no tracks"), "{error}");
    }
}
