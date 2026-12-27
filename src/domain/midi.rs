//
//   midi.rs
//   guitar_pro_mcp::domain::midi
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

//! Turns a song into a MIDI file.

use std::collections::BTreeMap;

use guitarpro::Song;
use guitarpro::audio::midi_export::{
    ChannelMix, MidiExportError, MidiExportOptions, score_to_midi,
};

use super::DomainError;
use super::analysis::score;
use super::create::check_range;
use super::numbers::TrackIndex;

/// Most semitones that the notes can be moved, up or down.
const MAX_TRANSPOSE: i8 = 36;
/// The highest value of volume and pan.
const MAX_MIX: u8 = 127;

/// What the MIDI file contains.
#[derive(Debug, Default)]
pub(crate) struct MidiOptions {
    /// Empty for all tracks.
    pub(crate) tracks: Vec<TrackIndex>,
    pub(crate) lyrics: bool,
    pub(crate) transpose: i8,
    /// Volume and pan instead of those of the song.
    pub(crate) mix: Vec<(TrackIndex, Option<u8>, Option<u8>)>,
}

/// Writes the song as a Standard MIDI File, with all repeats and jumps played.
///
/// # Errors
///
/// Fails if an option is out of range or if the song plays too many measures.
pub(crate) fn to_midi(song: &Song, options: &MidiOptions) -> Result<Vec<u8>, DomainError> {
    check_range(
        "the transposition",
        options.transpose,
        -MAX_TRANSPOSE..=MAX_TRANSPOSE,
    )?;
    let mut mix = BTreeMap::new();
    for &(track, volume, pan) in &options.mix {
        for (name, value) in [("the volume", volume), ("the pan", pan)] {
            check_range(name, value.unwrap_or(0), 0..=MAX_MIX)?;
        }
        let channel = song.channels.get(song.tracks[track.0].channel_index);
        let channel = channel.cloned().unwrap_or_default();
        let usual = |value: i8| u8::try_from(value).unwrap_or(0);
        let channel = ChannelMix {
            volume: volume.unwrap_or(usual(channel.volume)),
            pan: pan.unwrap_or(usual(channel.balance)),
        };
        mix.insert(track.0, channel);
    }
    let options = MidiExportOptions {
        tracks: options.tracks.iter().map(|track| track.0).collect(),
        lyrics: options.lyrics,
        transpose: options.transpose,
        mix,
    };
    score_to_midi(&score(song), &options).map_err(|error| {
        DomainError::Invalid(match error {
            MidiExportError::TooLong { played, .. } => format!(
                "with its repeats, the song plays {played} measures, but a MIDI file can have at most 10,000 measures"
            ),
            MidiExportError::DuplicateTrack(track) => {
                format!("track {} is listed twice", TrackIndex(track))
            }
            other => other.to_string(),
        })
    })
}
