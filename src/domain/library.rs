//
//   library.rs
//   guitar_pro_mcp::domain::library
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

//! All open songs.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{Document, DomainError};

/// The most songs that can be open at the same time.
pub(crate) const MAX_SONGS: usize = 16;

/// Names an open song, for example `song-3`. Ids are never used twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SongId(u32);

impl fmt::Display for SongId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "song-{}", self.0)
    }
}

/// An open song that can be shared between threads.
#[derive(Debug, Clone)]
pub(crate) struct Handle(Arc<Mutex<Document>>);

impl Handle {
    /// Waits until no other call uses the song. Must not be held while locking the library.
    ///
    /// After a panic the song can still be used, because edits replace it only as a whole.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Document> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The open songs, each with its own lock.
#[derive(Debug, Default)]
pub(crate) struct Library(Mutex<Songs>);

#[derive(Debug, Default)]
struct Songs {
    last_id: u32,
    open: BTreeMap<SongId, Handle>,
}

impl Songs {
    fn with_id(&self, id: &str) -> Result<(SongId, Handle), DomainError> {
        let mut open = self.open.iter();
        open.find(|(known, _)| known.to_string() == id)
            .map(|(id, handle)| (*id, handle.clone()))
            .ok_or_else(|| DomainError::UnknownSong { id: id.to_owned() })
    }

    fn with_source(&self, path: &str) -> Option<(SongId, Handle)> {
        let mut open = self.open.iter();
        open.find(|(_, handle)| {
            let source = &handle.lock().source;
            source.as_ref().is_some_and(|source| source.path == path)
        })
        .map(|(id, handle)| (*id, handle.clone()))
    }
}

impl Library {
    /// Adds a song. If a song with the same source is open already, that one is kept and returned.
    ///
    /// # Errors
    ///
    /// Fails if [`MAX_SONGS`] songs are open.
    pub(crate) fn insert(&self, document: Document) -> Result<(SongId, Handle), DomainError> {
        let mut songs = self.songs();
        if let Some(source) = &document.source
            && let Some(open) = songs.with_source(&source.path)
        {
            return Ok(open);
        }
        if songs.open.len() >= MAX_SONGS {
            let open = songs.open.iter().map(|(id, handle)| {
                let document = handle.lock();
                match &document.source {
                    Some(source) => format!("{id} ({})", source.path),
                    None => format!("{id} (new, \"{}\")", document.song.name),
                }
            });
            return Err(DomainError::TooManySongs {
                open: open.collect(),
            });
        }
        songs.last_id += 1;
        let id = SongId(songs.last_id);
        let handle = Handle(Arc::new(Mutex::new(document)));
        songs.open.insert(id, handle.clone());
        Ok((id, handle))
    }

    /// The open song that belongs to the file at `path`.
    pub(crate) fn find_source(&self, path: &str) -> Option<(SongId, Handle)> {
        self.songs().with_source(path)
    }

    /// The song with this id.
    ///
    /// # Errors
    ///
    /// Fails if no such song is open.
    pub(crate) fn get(&self, id: &str) -> Result<(SongId, Handle), DomainError> {
        self.songs().with_id(id)
    }

    /// Closes a song.
    ///
    /// # Errors
    ///
    /// Fails if no such song is open, or if it has unsaved changes and `discard` is not set.
    pub(crate) fn close(&self, id: &str, discard: bool) -> Result<(), DomainError> {
        let mut songs = self.songs();
        let (id, handle) = songs.with_id(id)?;
        if handle.lock().unsaved && !discard {
            return Err(DomainError::UnsavedChanges { id: id.to_string() });
        }
        songs.open.remove(&id);
        Ok(())
    }

    /// All open songs in the order they were opened.
    pub(crate) fn list(&self) -> Vec<(SongId, Handle)> {
        let songs = self.songs();
        let open = songs.open.iter();
        open.map(|(id, handle)| (*id, handle.clone())).collect()
    }

    fn songs(&self) -> MutexGuard<'_, Songs> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Source;
    use super::*;
    use crate::storage::FileFormat;
    use crate::test_songs;

    fn from_file(path: &str) -> Document {
        Document {
            source: Some(Source {
                path: path.to_owned(),
                format: FileFormat::Gp,
                hash: 0,
            }),
            unsaved: false,
            ..Document::new(test_songs::band())
        }
    }

    #[test]
    fn finds_songs_by_id_and_source() {
        let library = Library::default();
        let (first, _) = library.insert(from_file("a.gp")).unwrap();
        let (second, _) = library.insert(Document::new(test_songs::band())).unwrap();
        assert_eq!(
            (first.to_string(), second.to_string()),
            ("song-1".into(), "song-2".into())
        );
        assert_eq!(library.get("song-2").unwrap().0, second);
        assert_eq!(library.find_source("a.gp").unwrap().0, first);
        assert!(library.find_source("b.gp").is_none());
        assert_eq!(
            library.list().iter().map(|song| song.0).collect::<Vec<_>>(),
            [first, second]
        );
        for id in ["song-3", "song-", "1", "song-01", ""] {
            assert!(
                matches!(library.get(id), Err(DomainError::UnknownSong { .. })),
                "{id}"
            );
        }
    }

    #[test]
    fn opening_a_file_twice_gives_the_same_song() {
        let library = Library::default();
        let (id, handle) = library.insert(from_file("a.gp")).unwrap();
        handle.lock().song.name = "edited".to_owned();
        let (again, handle) = library.insert(from_file("a.gp")).unwrap();
        assert_eq!(again, id);
        assert_eq!(handle.lock().song.name, "edited");
    }

    #[test]
    fn refuses_more_songs_than_the_limit() {
        let library = Library::default();
        for number in 0..MAX_SONGS {
            library.insert(from_file(&format!("{number}.gp"))).unwrap();
        }
        let error = library.insert(from_file("new.gp")).unwrap_err().to_string();
        assert!(
            error.starts_with("16 songs are open, which is the limit: song-1 (0.gp), "),
            "{error}"
        );
        library.insert(from_file("3.gp")).unwrap();
        library.close("song-1", false).unwrap();
        assert_eq!(
            library.insert(from_file("new.gp")).unwrap().0.to_string(),
            "song-17"
        );
    }

    #[test]
    fn closes_unsaved_songs_only_if_asked() {
        let library = Library::default();
        library.insert(Document::new(test_songs::band())).unwrap();
        let error = library.close("song-1", false).unwrap_err();
        assert!(matches!(error, DomainError::UnsavedChanges { .. }));
        assert!(library.get("song-1").is_ok());
        library.close("song-1", true).unwrap();
        assert!(library.get("song-1").is_err());
    }

    #[test]
    fn a_song_can_be_used_after_a_panic() {
        let library = Library::default();
        let (_, handle) = library.insert(Document::new(test_songs::band())).unwrap();
        let other = handle.clone();
        let thread = std::thread::spawn(move || {
            let _guard = other.lock();
            panic!("a crash while the song is locked");
        });
        assert!(thread.join().is_err());
        assert_eq!(handle.lock().song.name, "Band");
    }
}
