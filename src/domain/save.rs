//
//   save.rs
//   guitar_pro_mcp::domain::save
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

//! Turns an open song into the bytes of a file and checks them.

use std::panic::{AssertUnwindSafe, catch_unwind};

use guitarpro::convert::loss::LossReport;
use guitarpro::{Song, Track};

use super::adapt::adapt;
use super::compare::{Loss, compare};
use super::numbers::{MeasureIndex, TrackIndex};
use super::{Document, DomainError};
use crate::storage::{
    ArchiveEntry, CodecError, Encoded, FileFormat, FileKind, OTHER_FILE, encode, file_kind,
};

/// Settings of `.gp` files that depend on the list of tracks.
const TRACK_VIEWS: [&str; 2] = ["Content/PartConfiguration", "Content/LayoutConfiguration"];
const GP_ASSETS: &str = "Content/Assets/";
/// The most strings of a track in Guitar Pro 3 to 5.
const MAX_STRINGS: usize = 7;
/// Entries that say nothing about the song.
const NOT_CONTENT: [&str; 3] = [
    "VERSION",
    "Thumbnails/thumbnail.png",
    "META-INF/container.xml",
];
const DISPLAY_SETTINGS: &str = "display settings";

/// A song in the bytes of a file, not yet written.
#[derive(Debug)]
pub(crate) struct Prepared {
    pub(crate) bytes: Vec<u8>,
    /// Everything in the song that the file does not contain.
    pub(crate) losses: Vec<Loss>,
    /// Why the file could not be checked. Only possible for MusicXML.
    pub(crate) unchecked: Option<String>,
    /// The embedded files that were written.
    pub(crate) entries: Vec<ArchiveEntry>,
}

/// Encodes a song, reads the result back and compares it with the song.
///
/// # Errors
///
/// Fails if the format cannot hold the song, naming the track and the measure if possible, or if
/// the result cannot be read back.
pub(crate) fn prepare(document: &Document, format: FileFormat) -> Result<Prepared, DomainError> {
    let song = &document.song;
    let kind = format.kind();
    check_strings(song, kind)?;
    let (entries, mut losses) = choose_entries(document, kind);
    let bytes_and_song = encode_and_read(song, format, &entries);
    let (encoded, read, unchecked) = match bytes_and_song {
        (Ok(encoded), Ok(read)) => (encoded, Some(read), None),
        (Ok(encoded), Err(reason)) if kind == FileKind::MusicXml => (encoded, None, Some(reason)),
        (Ok(_), Err(reason)) | (Err(reason), _) => {
            return Err(DomainError::Unwritable {
                format: kind,
                place: find_culprit(song, format),
                reason,
            });
        }
    };
    let mut reports = vec![encoded.losses];
    if let Some((read, report)) = read {
        losses.extend(compare(song, &read.song));
        reports.push(report);
    }
    for (what, count) in reports.iter().flat_map(LossReport::iter) {
        losses.push(Loss {
            what: what.to_owned(),
            count,
            places: Vec::new(),
        });
    }
    Ok(Prepared {
        bytes: encoded.bytes,
        losses,
        unchecked,
        entries,
    })
}

/// The crate would write a track with too many strings, but the file would be malformed.
fn check_strings(song: &Song, format: FileKind) -> Result<(), DomainError> {
    let old = matches!(format, FileKind::Gp3 | FileKind::Gp4 | FileKind::Gp5);
    let too_many = |track: &Track| track.strings.len() > MAX_STRINGS;
    match song.tracks.iter().position(too_many) {
        Some(index) if old => Err(DomainError::Unwritable {
            format,
            place: Some(format!("track {}", TrackIndex(index))),
            reason: format!("its tracks have at most {MAX_STRINGS} strings"),
        }),
        _ => Ok(()),
    }
}

type Attempt = (
    Result<Encoded, String>,
    Result<(Document, LossReport), String>,
);

/// Encodes a song and reads it back. A panic of the crate becomes an error.
fn encode_and_read(song: &Song, format: FileFormat, entries: &[ArchiveEntry]) -> Attempt {
    let unread = || Err("it was not written".to_owned());
    let encoded = guard(|| encode(&adapt(song, format.kind()), format, entries).map_err(reason));
    match encoded {
        Ok(encoded) => {
            let read = guard(|| {
                Document::read("", &encoded.bytes)
                    .map_err(|error| format!("the result cannot be read back: {error}"))
            });
            (Ok(encoded), read)
        }
        Err(error) => (Err(error), unread()),
    }
}

fn reason(error: CodecError) -> String {
    match error {
        CodecError::Encode { reason, .. } => reason,
        other => other.to_string(),
    }
}

fn guard<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // Nothing that the closures change is used after a panic.
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("the encoder or decoder crashed".to_owned()))
}

/// Encodes each measure of each track on its own to find the first one that fails.
fn find_culprit(song: &Song, format: FileFormat) -> Option<String> {
    let mut frame = song.clone();
    let tracks = std::mem::take(&mut frame.tracks);
    let headers = std::mem::take(&mut frame.measure_headers);
    for (index, mut track) in tracks.into_iter().enumerate() {
        let measures = std::mem::take(&mut track.measures);
        track.lyrics.clear();
        frame.tracks = vec![track];
        for (bar, (measure, header)) in measures.into_iter().zip(&headers).enumerate() {
            frame.tracks[0].measures = vec![measure];
            frame.measure_headers = vec![header.clone()];
            if !matches!(encode_and_read(&frame, format, &[]), (Ok(_), Ok(_))) {
                let (track, measure) = (TrackIndex(index), MeasureIndex(bar));
                return Some(format!("track {track}, measure {measure}"));
            }
        }
    }
    None
}

/// The embedded files of the source that the new file keeps, and what is lost with the others.
fn choose_entries(document: &Document, kind: FileKind) -> (Vec<ArchiveEntry>, Vec<Loss>) {
    let source = document.source.as_ref().map(|source| source.format.kind());
    let mut kept = Vec::new();
    let mut lost = Vec::new();
    for entry in &document.entries {
        let name = entry.name.as_str();
        // The crate does not write the reference from the score to the backing track.
        let is_asset = kind == FileKind::Gp && name.starts_with(GP_ASSETS);
        let is_view = document.tracks_changed && TRACK_VIEWS.contains(&name);
        if source == Some(kind) && !is_asset && !is_view {
            kept.push(entry.clone());
            continue;
        }
        if NOT_CONTENT.contains(&name) {
            continue;
        }
        lost.push(if file_kind(name) != OTHER_FILE {
            format!("embedded file {name}")
        } else if source == Some(kind) && is_view {
            "display settings of the tracks".to_owned()
        } else {
            DISPLAY_SETTINGS.to_owned()
        });
    }
    // The crate gives no access to the settings in these files.
    if source == Some(FileKind::Gpx) {
        lost.push(DISPLAY_SETTINGS.to_owned());
    }
    lost.dedup();
    let losses = lost.into_iter().map(|what| Loss {
        what,
        count: 1,
        places: Vec::new(),
    });
    (kept, losses.collect())
}

#[cfg(test)]
mod tests {
    use guitarpro::model::legacy::effects::{GraceEffect, TrillEffect};
    use guitarpro::model::legacy::key_signature::Duration;

    use super::*;
    use crate::test_songs;

    fn names(prepared: &Prepared) -> Vec<&str> {
        prepared
            .losses
            .iter()
            .map(|loss| loss.what.as_str())
            .collect()
    }

    fn backing_track() -> Document {
        Document::read("a.gp", &test_songs::with_backing_track())
            .unwrap()
            .0
    }

    #[test]
    fn loses_only_what_the_format_cannot_hold() {
        let mut graces = test_songs::band();
        graces.tracks[0].measures[0].voices[0].beats[1].notes[0]
            .effect
            .grace = Some(GraceEffect {
            duration: 32,
            fret: 5,
            ..GraceEffect::default()
        });
        graces.name = "Graces".to_owned();
        for (song, expected) in [
            (test_songs::band(), vec![("Guitar Pro 3", "key")]),
            (test_songs::tempo_changes(), vec![("MusicXML", "tempo")]),
            (
                test_songs::lyrics(),
                ["Guitar Pro 3", "MuseScore", "MusicXML"]
                    .map(|format| (format, "beats.syllables"))
                    .to_vec(),
            ),
            (
                graces,
                vec![
                    ("Guitar Pro 3", "key"),
                    ("MuseScore", "beats"),
                    ("MusicXML", "beats"),
                ],
            ),
        ] {
            for kind in FileKind::ALL {
                let prepared = prepare(&Document::new(song.clone()), kind.newest()).unwrap();
                let format = kind.to_string();
                let expected = expected
                    .iter()
                    .filter(|(name, _)| *name == format)
                    .map(|(_, what)| *what);
                // The crate reads the artist of MuseScore files from another field than it writes.
                let artist = (kind == FileKind::MuseScore).then_some("artist");
                let expected: Vec<_> = artist.into_iter().chain(expected).collect();
                assert_eq!(names(&prepared), expected, "{} as {format}", song.name);
                assert_eq!(prepared.unchecked, None);
            }
        }
    }

    #[test]
    fn reports_the_backing_track_and_the_mixer() {
        let mut document = backing_track();
        let prepared = prepare(&document, FileFormat::Gp).unwrap();
        assert_eq!(
            names(&prepared),
            ["embedded file Content/Assets/track.mp3", "sync_points"]
        );
        document.song.sync_points.clear();
        let (song, _) = test_songs::beat_attributes();
        document.song = song;
        let names = names(&prepare(&document, FileFormat::Gp).unwrap()).join(" ");
        assert!(names.contains("beats.change.volume"), "{names}");
        assert!(names.contains("Content/Assets/track.mp3"), "{names}");
    }

    #[test]
    fn keeps_or_reports_display_settings() {
        let mut document = backing_track();
        let has = |prepared: &Prepared, name: &str| {
            prepared.entries.iter().any(|entry| entry.name == name)
        };
        let prepared = prepare(&document, FileFormat::Gp).unwrap();
        assert!(has(&prepared, "Content/BinaryStylesheet") && has(&prepared, TRACK_VIEWS[0]));
        document.tracks_changed = true;
        let prepared = prepare(&document, FileFormat::Gp).unwrap();
        assert!(has(&prepared, "Content/BinaryStylesheet") && !has(&prepared, TRACK_VIEWS[0]));
        assert!(names(&prepared).contains(&"display settings of the tracks"));
        let prepared = prepare(&document, FileKind::Gp5.newest()).unwrap();
        assert!(prepared.entries.is_empty());
        assert!(names(&prepared).contains(&"display settings"));
    }

    #[test]
    fn always_reports_the_display_settings_of_gpx_files() {
        let bytes = encode(
            &adapt(&test_songs::band(), FileKind::Gpx),
            FileFormat::Gpx,
            &[],
        )
        .unwrap()
        .bytes;
        let document = Document::read("a.gpx", &bytes).unwrap().0;
        assert_eq!(
            names(&prepare(&document, FileFormat::Gpx).unwrap()),
            ["display settings"]
        );
    }

    #[test]
    fn names_the_measure_that_cannot_be_written() {
        let mut song = test_songs::band();
        song.tracks[1].measures[4].voices[0].beats[0].notes[0]
            .effect
            .trill = Some(TrillEffect {
            fret: 3,
            duration: Duration::default(),
        });
        let error = prepare(&Document::new(song), FileKind::Gp4.newest())
            .unwrap_err()
            .to_string();
        assert!(error.contains("track 2, measure 5"), "{error}");
        assert!(error.contains("Guitar Pro 4"), "{error}");
    }
}
