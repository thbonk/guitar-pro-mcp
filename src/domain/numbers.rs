//
//   numbers.rs
//   guitar_pro_mcp::domain::numbers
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

//! Zero-based positions in a song. The client sees them as numbers from 1.

use std::fmt;
use std::ops::Range;

use guitarpro::Song;

use super::DomainError;

/// Position of a track in a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct TrackIndex(pub(crate) usize);

/// Position of a measure in a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct MeasureIndex(pub(crate) usize);

impl TrackIndex {
    /// The track with this number.
    ///
    /// # Errors
    ///
    /// Fails if the song has no such track.
    pub(crate) fn from_number(song: &Song, number: usize) -> Result<Self, DomainError> {
        index("track", number, song.tracks.len()).map(Self)
    }
}

impl MeasureIndex {
    /// The measure with this number.
    ///
    /// # Errors
    ///
    /// Fails if the song has no such measure.
    pub(crate) fn from_number(song: &Song, number: usize) -> Result<Self, DomainError> {
        index("measure", number, song.measure_headers.len()).map(Self)
    }
}

/// The zero-based measures between two measure numbers, both included. Without `to`, there is only
/// one.
///
/// # Errors
///
/// Fails if a measure does not exist or the range is empty.
pub(crate) fn measure_range(
    song: &Song,
    from: usize,
    to: Option<usize>,
) -> Result<Range<usize>, DomainError> {
    let first = MeasureIndex::from_number(song, from)?;
    let last = MeasureIndex::from_number(song, to.unwrap_or(from))?;
    if last < first {
        return Err(DomainError::Invalid(format!(
            "a range cannot go from measure {first} to measure {last}"
        )));
    }
    Ok(first.0..last.0 + 1)
}

impl fmt::Display for TrackIndex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0 + 1)
    }
}

impl fmt::Display for MeasureIndex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0 + 1)
    }
}

fn index(what: &str, number: usize, count: usize) -> Result<usize, DomainError> {
    let index = number.checked_sub(1).filter(|&index| index < count);
    index.ok_or_else(|| {
        DomainError::Invalid(format!(
            "{what} {number} does not exist; {what}s 1 to {count} are valid"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs;

    #[test]
    fn numbers_start_at_1() {
        let song = test_songs::band();
        assert_eq!(TrackIndex::from_number(&song, 1).unwrap(), TrackIndex(0));
        assert_eq!(
            MeasureIndex::from_number(&song, 8).unwrap(),
            MeasureIndex(7)
        );
        assert_eq!(MeasureIndex(7).to_string(), "8");
    }

    #[test]
    fn errors_name_the_valid_numbers() {
        let song = test_songs::band();
        let track = |number| {
            TrackIndex::from_number(&song, number)
                .unwrap_err()
                .to_string()
        };
        assert_eq!(track(4), "track 4 does not exist; tracks 1 to 3 are valid");
        assert_eq!(track(0), "track 0 does not exist; tracks 1 to 3 are valid");
        let measure = MeasureIndex::from_number(&song, 11)
            .unwrap_err()
            .to_string();
        assert_eq!(
            measure,
            "measure 11 does not exist; measures 1 to 8 are valid"
        );
    }
}
