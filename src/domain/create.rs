//
//   create.rs
//   guitar_pro_mcp::domain::create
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

//! New songs and tracks.

use std::ops::RangeInclusive;

use guitarpro::audio::midi::DEFAULT_PERCUSSION_CHANNEL;
use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::{KeySignature, MeasureHeader, Song, TimeSignature, Track};

use super::DomainError;
use super::names::{Instrument, parse_tuning};
use super::normal::{free_channel, restore};

/// The most measures a song can have.
pub(crate) const MAX_MEASURES: usize = 2000;

/// The most strings a track can have.
const MAX_STRINGS: usize = 10;
/// The most frets a track can have.
pub(crate) const MAX_FRETS: u8 = 36;
/// The highest value of volume and pan.
pub(crate) const MAX_LEVEL: u8 = 127;
/// Lines of the tablature of a percussion track.
const PERCUSSION_LINES: i8 = 6;

/// What a new track is like.
#[derive(Debug, Clone)]
pub(crate) struct NewTrack {
    pub(crate) name: String,
    pub(crate) instrument: Instrument,
    /// Open strings from string 1 on; `None` chooses them by the instrument.
    pub(crate) tuning: Option<Vec<i8>>,
    pub(crate) capo: u8,
    pub(crate) frets: u8,
    /// `0xRRGGBB`
    pub(crate) color: i32,
    /// 0 to 127, like `pan`, where 64 is the middle.
    pub(crate) volume: u8,
    pub(crate) pan: u8,
}

impl NewTrack {
    pub(crate) fn new(name: String, instrument: Instrument) -> Self {
        Self {
            name,
            instrument,
            tuning: None,
            capo: 0,
            frets: 24,
            color: 0xff0000,
            volume: 104,
            pan: 64,
        }
    }
}

/// What a new song is like.
#[derive(Debug, Clone)]
pub(crate) struct NewSong {
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) tempo: i16,
    pub(crate) time_signature: TimeSignature,
    pub(crate) key: KeySignature,
    pub(crate) measures: usize,
    pub(crate) tracks: Vec<NewTrack>,
}

/// Checks a tempo in beats per minute.
///
/// # Errors
///
/// Fails if it is not between 1 and 999.
pub(crate) fn check_tempo(tempo: i64) -> Result<i16, DomainError> {
    i16::try_from(tempo)
        .ok()
        .filter(|tempo| (1..=999).contains(tempo))
        .ok_or_else(|| {
            DomainError::Invalid(format!(
                "the tempo must be 1 to 999 quarter notes per minute, not {tempo}"
            ))
        })
}

/// The time signature with this text, such as `6/8`.
///
/// # Errors
///
/// Fails if Guitar Pro has no such time signature.
pub(crate) fn parse_time_signature(text: &str) -> Result<TimeSignature, DomainError> {
    let parts = text.split_once('/').and_then(|(numerator, denominator)| {
        let numerator: i8 = numerator.trim().parse().ok()?;
        let denominator: u16 = denominator.trim().parse().ok()?;
        let valid = (1..=32).contains(&numerator) && [1, 2, 4, 8, 16, 32].contains(&denominator);
        valid.then_some((numerator, denominator))
    });
    let Some((numerator, denominator)) = parts else {
        return Err(DomainError::Invalid(format!(
            "\"{text}\" is not a time signature. It has 1 to 32 beats of the value 1, 2, 4, 8, 16 or 32, such as 6/8"
        )));
    };
    Ok(TimeSignature {
        numerator,
        denominator: Duration {
            value: denominator,
            ..Duration::default()
        },
        beams: beam_groups(numerator.unsigned_abs(), denominator),
    })
}

/// The eighth notes under each of the four beams of a measure.
fn beam_groups(numerator: u8, denominator: u16) -> Vec<u8> {
    let eighths = u16::from(numerator) * 8 / denominator;
    let usual = if denominator >= 8 && numerator % 3 == 0 {
        3
    } else {
        2
    };
    let group = usual.max(eighths.div_ceil(4));
    let beams = (0..4).map(|index| eighths.saturating_sub(index * group).min(group));
    beams
        .map(|beam| u8::try_from(beam).unwrap_or(u8::MAX))
        .collect()
}

/// Creates a song in normal form with empty measures.
///
/// # Errors
///
/// Fails if a value is out of range.
pub(crate) fn create_song(new: &NewSong) -> Result<Song, DomainError> {
    if !(1..=MAX_MEASURES).contains(&new.measures) {
        return Err(DomainError::Invalid(format!(
            "the number of measures must be 1 to {MAX_MEASURES}, not {}",
            new.measures
        )));
    }
    if new.tracks.is_empty() {
        return Err(DomainError::Invalid(
            "a song needs at least one track".to_owned(),
        ));
    }
    let header = MeasureHeader {
        time_signature: new.time_signature.clone(),
        key_signature: new.key.clone(),
        ..MeasureHeader::default()
    };
    let mut song = Song {
        name: new.title.clone(),
        artist: new.artist.clone(),
        tempo: new.tempo,
        measure_headers: vec![header; new.measures],
        tracks: Vec::new(),
        ..Song::default()
    };
    restore(&mut song);
    for (position, track) in new.tracks.iter().enumerate() {
        add_track(&mut song, track, position)?;
    }
    Ok(song)
}

/// Adds a track with empty measures at the zero-based `position`.
///
/// # Errors
///
/// Fails if a value is out of range or no MIDI channel is free.
pub(crate) fn add_track(
    song: &mut Song,
    new: &NewTrack,
    position: usize,
) -> Result<(), DomainError> {
    check_range("the number of frets", new.frets, 1..=MAX_FRETS)?;
    check_range("the capo", new.capo, 0..=new.frets - 1)?;
    check_range("the volume", new.volume, 0..=MAX_LEVEL)?;
    check_range("the pan", new.pan, 0..=MAX_LEVEL)?;
    let mut track = Track {
        name: new.name.clone(),
        offset: new.capo.into(),
        fret_count: new.frets,
        color: new.color,
        measures: Vec::new(),
        ..Track::default()
    };
    let (program, channel) = match new.instrument {
        Instrument::Percussion if new.tuning.is_some() => {
            return Err(DomainError::Invalid(
                "a percussion track has no tuning".to_owned(),
            ));
        }
        Instrument::Percussion => {
            track.percussion_track = true;
            track.strings = (1..=PERCUSSION_LINES).map(|line| (line, 0)).collect();
            (0, usize::from(DEFAULT_PERCUSSION_CHANNEL))
        }
        Instrument::Program(program) => {
            let tuning = match &new.tuning {
                Some(tuning) => {
                    check_tuning(tuning)?;
                    tuning.clone()
                }
                None => default_tuning(program)?,
            };
            track.strings = (1..).zip(tuning).collect();
            let channel = free_channel(song).ok_or_else(|| {
                DomainError::Invalid(
                    "no MIDI channel is free for another track; remove a track first".to_owned(),
                )
            })?;
            (program, channel)
        }
    };
    let shared = song
        .tracks
        .iter()
        .any(|other| other.channel_index == channel);
    track.midi_program_gpif = Some(program.into());
    track.channel_index = channel;
    track.port = u8::try_from(channel / 16 + 1).unwrap_or(1);
    song.tracks.insert(position.min(song.tracks.len()), track);
    // The new track is in place, so its own channel is not free any more.
    let effects = free_channel(song)
        .filter(|effects| {
            !matches!(new.instrument, Instrument::Percussion) && effects / 16 == channel / 16
        })
        .unwrap_or(channel);
    if let Some(channel) = song.channels.get_mut(channel).filter(|_| !shared) {
        channel.effect_channel = u8::try_from(effects).unwrap_or(channel.effect_channel);
        channel.instrument = program.into();
        channel.volume = i8::try_from(new.volume).unwrap_or(i8::MAX);
        channel.balance = i8::try_from(new.pan).unwrap_or(i8::MAX);
    }
    restore(song);
    Ok(())
}

/// Checks the pitches of open strings.
pub(crate) fn check_tuning(tuning: &[i8]) -> Result<(), DomainError> {
    if (1..=MAX_STRINGS).contains(&tuning.len()) {
        Ok(())
    } else {
        Err(DomainError::Invalid(format!(
            "a tuning has 1 to {MAX_STRINGS} strings, not {}",
            tuning.len()
        )))
    }
}

/// Standard tuning of a bass or a guitar.
fn default_tuning(program: u8) -> Result<Vec<i8>, DomainError> {
    parse_tuning(match program {
        32..=39 => "bass standard",
        _ => "guitar standard",
    })
}

/// Checks a value and names it in the error.
pub(crate) fn check_range<T: PartialOrd + std::fmt::Display>(
    name: &str,
    value: T,
    valid: RangeInclusive<T>,
) -> Result<(), DomainError> {
    if valid.contains(&value) {
        return Ok(());
    }
    let (first, last) = (valid.start(), valid.end());
    Err(DomainError::Invalid(format!(
        "{name} must be {first} to {last}, not {value}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{FileFormat, encode};
    use crate::test_songs;

    fn new_song(tracks: Vec<NewTrack>) -> NewSong {
        NewSong {
            title: "New".to_owned(),
            artist: String::new(),
            tempo: 90,
            time_signature: parse_time_signature("6/8").unwrap(),
            key: KeySignature::default(),
            measures: 3,
            tracks,
        }
    }

    fn guitar() -> NewTrack {
        NewTrack::new("Guitar".to_owned(), Instrument::Program(25))
    }

    #[test]
    fn creates_a_song_that_can_be_written() {
        let drums = NewTrack::new("Drums".to_owned(), Instrument::Percussion);
        let bass = NewTrack::new("Bass".to_owned(), Instrument::Program(33));
        let song = create_song(&new_song(vec![guitar(), bass, drums])).unwrap();
        assert_eq!(song.tempo, 90);
        assert_eq!(song.measure_headers.len(), 3);
        assert_eq!(song.tracks[0].strings.len(), 6);
        assert_eq!(song.tracks[1].strings, [(1, 43), (2, 38), (3, 33), (4, 28)]);
        assert!(song.tracks[2].percussion_track);
        assert_eq!(song.tracks[2].channel_index, 9);
        assert_ne!(song.tracks[0].channel_index, song.tracks[1].channel_index);
        assert_eq!(song.channels[song.tracks[1].channel_index].instrument, 33);
        encode(&song, FileFormat::Gp, &[]).unwrap();
    }

    #[test]
    fn adds_a_track_in_the_middle() {
        let mut song = test_songs::band();
        let mut new = guitar();
        (new.capo, new.volume, new.pan) = (2, 80, 10);
        new.tuning = Some(vec![62, 55]);
        add_track(&mut song, &new, 1).unwrap();
        let track = &song.tracks[1];
        assert_eq!(
            (track.name.as_str(), track.number, track.offset),
            ("Guitar", 2, 2)
        );
        assert_eq!(track.strings, [(1, 62), (2, 55)]);
        assert_eq!(track.measures.len(), 8);
        let channel = &song.channels[track.channel_index];
        assert_eq!((channel.volume, channel.balance), (80, 10));
        assert_ne!(usize::from(channel.effect_channel), track.channel_index);
        let shared = song
            .tracks
            .iter()
            .filter(|other| other.channel_index == track.channel_index);
        assert_eq!(shared.count(), 1);
    }

    #[test]
    fn refuses_values_out_of_range() {
        let mut song = test_songs::band();
        for change in [
            (|new| new.tuning = Some(vec![])) as fn(&mut NewTrack),
            |new| new.tuning = Some(vec![60; 11]),
            |new| new.frets = 100,
            |new| new.capo = 30,
            |new| new.volume = 200,
            |new| new.pan = 128,
        ] {
            let mut new = guitar();
            change(&mut new);
            assert!(add_track(&mut song, &new, 0).is_err(), "{new:?}");
        }
        assert!(
            create_song(&NewSong {
                measures: 0,
                ..new_song(vec![guitar()])
            })
            .is_err()
        );
        assert!(create_song(&new_song(vec![])).is_err());
        for tempo in [0, 1000, -5] {
            assert!(
                check_tempo(tempo)
                    .unwrap_err()
                    .to_string()
                    .contains("1 to 999")
            );
        }
        for text in ["4", "0/4", "4/3", "33/4", "a/4", "-1/4", "4/64"] {
            assert!(parse_time_signature(text).is_err(), "{text}");
        }
    }

    #[test]
    fn reports_when_no_channel_is_free() {
        let mut song = test_songs::band();
        let error = loop {
            if let Err(error) = add_track(&mut song, &guitar(), 0) {
                break error.to_string();
            }
        };
        assert!(error.contains("channel"), "{error}");
        assert!(song.tracks.len() > 20);
        let drums = NewTrack::new("Drums".to_owned(), Instrument::Percussion);
        add_track(&mut song, &drums, 0).unwrap();
    }
}
