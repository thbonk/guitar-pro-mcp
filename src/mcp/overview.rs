//
//   overview.rs
//   guitar_pro_mcp::mcp::overview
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

//! The short description of a song.

use guitarpro::{Song, Track};
use serde::Serialize;

use crate::domain::names::{key_name, pitch_name, program_name};

/// What a client needs to know first about a song.
#[derive(Debug, Serialize)]
pub(crate) struct Overview {
    title: String,
    artist: String,
    tempo: i16,
    time_signature: String,
    key: String,
    measures: usize,
    tracks: Vec<TrackOverview>,
}

/// What a client needs to know first about a track.
#[derive(Debug, Serialize)]
pub(crate) struct TrackOverview {
    track: usize,
    name: String,
    instrument: String,
    /// Open strings from string 1 on; empty for percussion.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tuning: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    capo: i32,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

impl Overview {
    pub(crate) fn new(song: &Song) -> Self {
        let first = song.measure_headers.first();
        Self {
            title: song.name.clone(),
            artist: song.artist.clone(),
            tempo: song.tempo,
            time_signature: first.map(time_signature).unwrap_or_default(),
            key: first
                .map(|header| key_name(&header.key_signature))
                .unwrap_or_default(),
            measures: song.measure_headers.len(),
            tracks: (1..)
                .zip(&song.tracks)
                .map(|(number, track)| TrackOverview::new(song, number, track))
                .collect(),
        }
    }
}

fn time_signature(header: &guitarpro::MeasureHeader) -> String {
    let signature = &header.time_signature;
    format!("{}/{}", signature.numerator, signature.denominator.value)
}

impl TrackOverview {
    pub(crate) fn new(song: &Song, number: usize, track: &Track) -> Self {
        let channel = song.channels.get(track.channel_index);
        let program = track
            .midi_program_gpif
            .or(channel.map(|channel| channel.instrument));
        let strings = track.strings.iter();
        Self {
            track: number,
            name: track.name.clone(),
            instrument: if track.percussion_track {
                "percussion".to_owned()
            } else {
                program.map(program_name).unwrap_or_default()
            },
            tuning: if track.percussion_track {
                Vec::new()
            } else {
                strings.map(|string| pitch_name(string.1.into())).collect()
            },
            capo: track.offset,
        }
    }
}
