//
//   lyrics.rs
//   guitar_pro_mcp::domain::edit::lyrics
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

//! Lyrics of a track: the text of its lines and the syllables on its beats.

use guitarpro::edit::lyrics::{
    LyricsError, ProjectionStats, line_text, project_tracks, to_track_lyrics,
};
use guitarpro::model::legacy::lyric::Lyrics;
use guitarpro::{Beat, BeatStatus, Measure, Note, Song, Track, Voice};

use super::super::DomainError;
use super::super::normal::voices_mut;
use super::super::numbers::{MeasureIndex, TrackIndex};

/// The most lines of lyrics.
pub(crate) const LINES: u8 = 5;

/// Brings the text of the lines up to date after the beats of a track changed. A line whose
/// syllables are as before keeps its text, which may have more syllables than there are notes.
pub(super) fn update_text(before: &Track, after: &mut Track) {
    for line in 0..LINES {
        let text =
            |track: &Track| line_text(track, line.into()).map(|text| (line, text.start, text.text));
        let new = text(after);
        if new != text(before) {
            after.lyrics.retain(|(number, ..)| *number != line);
            after.lyrics.extend(new);
        }
    }
    after.lyrics.sort_by_key(|(number, ..)| *number);
}

/// A line of lyrics in Guitar Pro's notation: spaces between words, hyphens between syllables.
#[derive(Debug, Clone)]
pub(crate) struct NewLine {
    /// Zero-based.
    pub(crate) line: u8,
    pub(crate) from: MeasureIndex,
    pub(crate) text: String,
}

/// Replaces lines of lyrics. Returns the number of syllables on beats, and for each line the
/// number of those for which there is no note.
pub(crate) fn set_lines(track: &mut Track, lines: &[NewLine]) -> (usize, Vec<usize>) {
    let mut stage = track.clone();
    stage.lyrics.clear();
    voices_mut(&mut stage)
        .flat_map(|voice| &mut voice.beats)
        .for_each(|beat| beat.lyrics.clear());
    let stage = place(stage, lines);
    let mut placed = 0;
    let mut left = Vec::new();
    for new in lines {
        let line = usize::from(new.line);
        track.lyrics.retain(|(number, ..)| *number != new.line);
        let text = stage
            .lyrics
            .iter()
            .filter(|(number, ..)| *number == new.line);
        track.lyrics.extend(text.cloned());
        let mut found = 0;
        let staged = stage.measures.iter().flat_map(|measure| &measure.voices);
        let staged = staged.flat_map(|voice| &voice.beats);
        let beats = voices_mut(track).flat_map(|voice| &mut voice.beats);
        for (beat, staged) in beats.zip(staged) {
            let syllable = staged.lyrics.get(line).cloned().unwrap_or_default();
            found += usize::from(!syllable.is_empty());
            if beat.lyrics.is_empty() && syllable.is_empty() {
                continue;
            }
            let count = beat.lyrics.len().max(LINES.into());
            beat.lyrics.resize(count, String::new());
            beat.lyrics[line] = syllable;
            if beat.lyrics.iter().all(String::is_empty) {
                beat.lyrics.clear();
            }
        }
        placed += found;
        left.push(count_syllables(&new.text).saturating_sub(found));
    }
    track.lyrics.sort_by_key(|(number, ..)| *number);
    (placed, left)
}

/// Copies the lyrics of a track to others.
///
/// # Errors
///
/// Fails if the source has no lyrics, or if a target is the source, named twice or percussion.
pub(crate) fn copy_lyrics(
    song: &mut Song,
    source: TrackIndex,
    targets: &[TrackIndex],
) -> Result<Vec<ProjectionStats>, DomainError> {
    let invalid = |text: String| Err(DomainError::Invalid(text));
    let has_syllables = |beat: &Beat| beat.lyrics.iter().any(|syllable| !syllable.is_empty());
    let track = &song.tracks[source.0];
    let voices = track.measures.iter().flat_map(|measure| &measure.voices);
    if track.lyrics.is_empty() && !voices.flat_map(|voice| &voice.beats).any(has_syllables) {
        return invalid(format!("track {source} has no lyrics"));
    }
    if targets.is_empty() {
        return invalid("name at least one track that gets the lyrics".to_owned());
    }
    let pairs: Vec<_> = targets.iter().map(|target| (target.0, source.0)).collect();
    project_tracks(song, &pairs).or_else(|error| {
        invalid(match error {
            LyricsError::SameTrack(track) => {
                format!("track {} already has these lyrics", TrackIndex(track))
            }
            LyricsError::Percussion(track) => {
                format!(
                    "track {} is a percussion track and cannot have lyrics",
                    TrackIndex(track)
                )
            }
            LyricsError::TargetTwice(track) => {
                format!("track {} is named twice", TrackIndex(track))
            }
            other => other.to_string(),
        })
    })
}

/// Lets the crate put lines on the beats of a track without lyrics.
fn place(track: Track, lines: &[NewLine]) -> Track {
    let lines = lines.iter().map(|new| {
        let from = u16::try_from(new.from.0 + 1).unwrap_or(u16::MAX);
        (new.line, from, new.text.clone())
    });
    let mut song = Song {
        lyrics: Lyrics {
            track_choice: 1,
            lines: lines.collect(),
        },
        tracks: vec![track],
        ..Song::default()
    };
    to_track_lyrics(&mut song);
    song.tracks.remove(0)
}

/// How many beats a text needs, counted with a track that has more than enough notes.
fn count_syllables(text: &str) -> usize {
    let note = Beat {
        notes: vec![Note::default()],
        status: BeatStatus::Normal,
        ..Beat::default()
    };
    let endless = Track {
        measures: vec![Measure {
            voices: vec![Voice {
                beats: vec![note; text.len() + 1],
                ..Voice::default()
            }],
            ..Measure::default()
        }],
        ..Track::default()
    };
    let line = NewLine {
        line: 0,
        from: MeasureIndex(0),
        text: text.to_owned(),
    };
    let placed = place(endless, &[line]);
    let beats = &placed.measures[0].voices[0].beats;
    beats.iter().filter(|beat| !beat.lyrics.is_empty()).count()
}
