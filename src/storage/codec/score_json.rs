//
//   score_json.rs
//   guitar_pro_mcp::storage::codec::score_json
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

//! The crate's own score format in JSON.

use guitarpro::Song;
use guitarpro::convert::legacy::loaded_score_to_legacy_song_with_losses;
use guitarpro::convert::loss::LossReport;
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::model::optimized::LoadedScore;
use guitarpro::model::optimized::global::Score;

use super::super::CodecError;
use super::super::format::FileKind;

/// Reads score JSON.
///
/// # Errors
///
/// Fails if the file is damaged or of a newer version of the format.
pub(super) fn decode(bytes: &[u8]) -> Result<(Song, LossReport), CodecError> {
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let score: Score = serde_json::from_slice(text).map_err(|error| CodecError::Damaged {
        format: FileKind::ScoreJson,
        reason: error.to_string(),
    })?;
    let loaded = LoadedScore {
        score,
        layout: None,
    };
    Ok(loaded_score_to_legacy_song_with_losses(&loaded))
}

/// Writes score JSON.
///
/// # Errors
///
/// Fails if the song cannot be serialised.
pub(super) fn encode(song: &Song) -> Result<Vec<u8>, CodecError> {
    serde_json::to_vec(&legacy_song_to_loaded_score(song).score).map_err(|error| {
        CodecError::Encode {
            format: FileKind::ScoreJson,
            reason: error.to_string(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs;

    #[test]
    fn rejects_a_newer_version_of_the_format() {
        let bytes = encode(&test_songs::band()).unwrap();
        let mut score: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        score["format_version"] = 1000.into();
        let error = decode(score.to_string().as_bytes())
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with("the score JSON file is damaged: ") && error.contains("1000"),
            "{error}"
        );
    }

    #[test]
    fn rejects_other_json() {
        assert!(decode(b"{\"name\": \"x\"}").is_err());
    }
}
