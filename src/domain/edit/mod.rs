//
//   mod.rs
//   guitar_pro_mcp::domain::edit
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

//! Changes to a song in memory.

pub(crate) mod chords;
pub(crate) mod fingering;
pub(crate) mod headers;
pub(crate) mod lyrics;
pub(crate) mod measures;
pub(crate) mod song;
pub(crate) mod tracks;
pub(crate) mod voices;

use guitarpro::Song;

use super::normal::restore;
use super::{Document, DomainError};

/// Applies a change completely or not at all, and restores numbers and positions.
///
/// # Errors
///
/// Fails if `change` fails. The song is unchanged then, also if `change` panics.
pub(crate) fn edit<T>(
    document: &mut Document,
    change: impl FnOnce(&mut Song) -> Result<T, DomainError>,
) -> Result<T, DomainError> {
    let mut song = document.song.clone();
    let outcome = change(&mut song)?;
    restore(&mut song);
    document.song = song;
    document.unsaved = true;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs;

    #[test]
    fn a_failed_edit_changes_nothing() {
        let mut document = Document::new(test_songs::band());
        document.unsaved = false;
        let before = format!("{:?}", document.song);
        let failed: Result<(), _> = edit(&mut document, |song| {
            song.tracks.clear();
            Err(DomainError::Invalid("no".to_owned()))
        });
        assert!(failed.is_err());
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            edit(&mut document, |song| -> Result<(), DomainError> {
                song.measure_headers.clear();
                panic!("halfway")
            })
        }));
        assert!(panicked.is_err());
        assert_eq!(format!("{:?}", document.song), before);
        assert!(!document.unsaved);
    }

    #[test]
    fn an_edit_restores_the_numbers() {
        let mut document = Document::new(test_songs::band());
        document.unsaved = false;
        edit(&mut document, |song| {
            song.measure_headers.remove(0);
            song.tracks.iter_mut().for_each(|track| {
                track.measures.remove(0);
            });
            Ok(())
        })
        .unwrap();
        assert_eq!(document.song.measure_headers[0].number, 1);
        assert_eq!(document.song.tracks[1].measures[6].number, 7);
        assert!(document.unsaved);
    }
}
