//
//   musicxml.rs
//   guitar_pro_mcp::storage::codec::musicxml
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

//! MusicXML files, partwise and timewise.

use guitarpro::Song;
use guitarpro::convert::guitarpro::musicxml_to_legacy_song_with_losses;
use guitarpro::convert::loss::LossReport;
use guitarpro::convert::musicxml::{loaded_score_to_score_partwise, song_to_score_partwise};
use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use guitarpro::model::musicxml::measure::MusicData;
use guitarpro::model::musicxml::{ScorePartwise, ScoreTimewise};
use quick_xml::de::from_str;
use quick_xml::events::Event;

use super::super::CodecError;
use super::super::format::FileKind;

const DECLARATION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;

/// Reads a MusicXML file.
///
/// # Errors
///
/// Fails if the file is damaged or uses notation in a way the crate does not know.
pub(super) fn decode(bytes: &[u8]) -> Result<(Song, LossReport), CodecError> {
    let damaged = |reason: String| CodecError::Damaged {
        format: FileKind::MusicXml,
        reason,
    };
    let text = std::str::from_utf8(bytes).map_err(|error| damaged(error.to_string()))?;
    let root = root_element(text).map_err(|error| damaged(error.to_string()))?;
    let parsed = if root.starts_with("<score-timewise") {
        from_str::<ScoreTimewise>(root).map(ScoreTimewise::into_partwise)
    } else {
        from_str::<ScorePartwise>(root)
    };
    let score = parsed.map_err(|error| damaged(error.to_string()))?;
    Ok(musicxml_to_legacy_song_with_losses(&score))
}

/// Writes partwise MusicXML.
///
/// # Errors
///
/// Fails if the song cannot be serialised.
pub(super) fn encode(song: &Song) -> Result<Vec<u8>, CodecError> {
    let mut score = song_to_score_partwise(song);
    add_signature_changes(&mut score, song);
    let xml = quick_xml::se::to_string(&score).map_err(|error| CodecError::Encode {
        format: FileKind::MusicXml,
        reason: error.to_string(),
    })?;
    let root = xml.trim_start_matches(DECLARATION).trim_start();
    Ok(format!("{DECLARATION}\n{root}").into_bytes())
}

/// Adds the changes of time and key signature after the first measure.
///
/// The crate has two conversions to MusicXML: the one from `Song` keeps strings and frets but
/// drops these changes, the one from `Score` does the opposite.
fn add_signature_changes(score: &mut ScorePartwise, song: &Song) {
    let source = loaded_score_to_score_partwise(&legacy_song_to_loaded_score(song));
    for (part, source) in score.parts.iter_mut().zip(source.parts) {
        for (measure, source) in part.measures.iter_mut().zip(source.measures).skip(1) {
            for data in source.music_data {
                if let MusicData::Attributes(mut change) = data
                    && !(change.times.is_empty() && change.keys.is_empty())
                {
                    // Everything else belongs to the other conversion.
                    change.divisions = None;
                    change.staves = None;
                    change.clefs.clear();
                    change.staff_details.clear();
                    change.transposes.clear();
                    measure.music_data.insert(0, MusicData::Attributes(change));
                    break;
                }
            }
        }
    }
}

/// The text from the root element on. The crate's types cannot be read with a document type
/// declaration in front.
fn root_element(text: &str) -> Result<&str, quick_xml::Error> {
    let text = text.trim_start_matches('\u{feff}');
    let mut reader = quick_xml::Reader::from_str(text);
    loop {
        let start = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match reader.read_event()? {
            Event::Start(_) | Event::Empty(_) => return Ok(text.get(start..).unwrap_or_default()),
            Event::Eof => return Ok(""),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::played;
    use super::*;
    use crate::test_songs;

    const PART_LIST: &str =
        r#"<part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>"#;
    const NOTE: &str = r#"<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>"#;

    #[test]
    fn reads_partwise_and_timewise_files_with_a_document_type() {
        for text in [
            format!(
                "<?xml version=\"1.0\"?><!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\" [<!ENTITY a \"b>\">]><score-partwise version=\"4.0\"><work><work-title>Lied</work-title></work>{PART_LIST}<part id=\"P1\"><measure number=\"1\">{NOTE}</measure></part></score-partwise>"
            ),
            format!(
                "\u{feff}<score-timewise version=\"4.0\"><work><work-title>Lied</work-title></work>{PART_LIST}<measure number=\"1\"><part id=\"P1\">{NOTE}</part></measure></score-timewise>"
            ),
        ] {
            let (song, _) = decode(text.as_bytes()).unwrap();
            assert_eq!(song.name, "Lied");
            assert_eq!(song.tracks[0].name, "Flute");
            assert_eq!(played(&song, 0).len(), 1);
        }
    }

    #[test]
    fn writes_a_file_with_declaration_and_notes() {
        let song = test_songs::band();
        let bytes = encode(&song).unwrap();
        assert!(bytes.starts_with(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise"));
        let (read, _) = decode(&bytes).unwrap();
        assert_eq!(played(&read, 0), played(&song, 0));
    }

    #[test]
    fn names_the_error_in_a_damaged_file() {
        let error = decode(b"<score-partwise><part-list>").unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("the MusicXML file is damaged: "),
            "{error}"
        );
    }
}
