//
//   layout.rs
//   guitar_pro_mcp::domain::layout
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

//! Layout files, which hold display hints for one exact version of a song file.

use guitarpro::Song;
use guitarpro::model::optimized::display::{
    DisplayHint, DisplayHintKind, LayoutFile, layout_checksum,
};
use guitarpro::model::optimized::global::{MeasureIndex as HintMeasure, TrackId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DomainError;
use super::numbers::{MeasureIndex, TrackIndex};

/// The extension of layout files.
pub(crate) const EXTENSION: &str = "msorlayout";

/// Limits of the factors for spacing and size.
const MIN_FACTOR: f32 = 0.1;
const MAX_FACTOR: f32 = 10.0;

/// The display hints of a layout file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LayoutForm {
    /// Measures after which a new line starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) line_breaks_after: Vec<usize>,
    /// Measures after which a new page starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) page_breaks_after: Vec<usize>,
    /// Factor for the space between staves; 1 is the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) staff_spacing: Option<f32>,
    /// Factor for the size; 1 is the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) zoom: Option<f32>,
    /// Numbers of the tracks that are not shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) hidden_tracks: Vec<usize>,
    /// Heights of single tracks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) track_heights: Vec<TrackHeight>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackHeight {
    /// Track number.
    track: usize,
    /// Height in pixels.
    height: u16,
}

/// Writes a layout file for the song file with the content `song_bytes`.
///
/// # Errors
///
/// Fails if there are no hints, or if one of them does not suit the song.
pub(crate) fn write_layout(
    song: &Song,
    song_bytes: &[u8],
    form: &LayoutForm,
) -> Result<Vec<u8>, DomainError> {
    if *form == LayoutForm::default() {
        return Err(DomainError::Invalid(
            "give at least one display hint".to_owned(),
        ));
    }
    let mut hints = Vec::new();
    let mut song_hint = |kind| hints.push(hint(0, None, kind));
    for (name, factor, kind) in [
        (
            "staff_spacing",
            form.staff_spacing,
            DisplayHintKind::StaffSpacing as fn(f32) -> DisplayHintKind,
        ),
        ("zoom", form.zoom, DisplayHintKind::ZoomLevel),
    ] {
        let Some(factor) = factor else {
            continue;
        };
        if !(MIN_FACTOR..=MAX_FACTOR).contains(&factor) {
            return Err(DomainError::Invalid(format!(
                "{name} must be {MIN_FACTOR} to {MAX_FACTOR}, not {factor}"
            )));
        }
        song_hint(kind(factor));
    }
    for (breaks, kind) in [
        (&form.line_breaks_after, DisplayHintKind::SystemBreak),
        (&form.page_breaks_after, DisplayHintKind::PageBreak),
    ] {
        for &number in breaks {
            let next = MeasureIndex::from_number(song, number)?.0 + 1;
            if next == song.measure_headers.len() {
                return Err(DomainError::Invalid(format!(
                    "measure {number} is the last one; there is nothing to break after it"
                )));
            }
            hints.push(hint(next, None, kind.clone()));
        }
    }
    for &number in &form.hidden_tracks {
        let track = TrackIndex::from_number(song, number)?;
        hints.push(hint(0, Some(track), DisplayHintKind::HideStaff));
    }
    for height in &form.track_heights {
        let track = TrackIndex::from_number(song, height.track)?;
        hints.push(hint(
            0,
            Some(track),
            DisplayHintKind::TrackHeight(height.height),
        ));
    }
    let file = LayoutFile::new(layout_checksum(song_bytes), hints);
    file.to_bytes()
        .map_err(|error| DomainError::Invalid(error.to_string()))
}

/// Reads a layout file and tells whether it belongs to the content `song_bytes` of the song file.
///
/// # Errors
///
/// Fails if `bytes` are not a layout file.
pub(crate) fn read_layout(
    bytes: &[u8],
    song_bytes: &[u8],
) -> Result<(LayoutForm, bool), DomainError> {
    let file = LayoutFile::from_bytes(bytes)
        .map_err(|error| DomainError::Invalid(format!("this is not a layout file: {error}")))?;
    let mut form = LayoutForm::default();
    for hint in &file.hints {
        let track = hint.track_id.map(|track| usize::from(track.0) + 1);
        // The number of the measure before the hint, which is zero-based here.
        let before = usize::from(hint.measure_index.0);
        match (&hint.kind, track) {
            (DisplayHintKind::SystemBreak, _) => form.line_breaks_after.push(before),
            (DisplayHintKind::PageBreak, _) => form.page_breaks_after.push(before),
            (DisplayHintKind::StaffSpacing(factor), _) => form.staff_spacing = Some(*factor),
            (DisplayHintKind::ZoomLevel(factor), _) => form.zoom = Some(*factor),
            (DisplayHintKind::HideStaff, Some(track)) => form.hidden_tracks.push(track),
            (DisplayHintKind::TrackHeight(height), Some(track)) => {
                form.track_heights.push(TrackHeight {
                    track,
                    height: *height,
                });
            }
            (DisplayHintKind::HideStaff | DisplayHintKind::TrackHeight(_), None) => {}
        }
    }
    Ok((form, file.matches_song(song_bytes)))
}

fn hint(measure: usize, track: Option<TrackIndex>, kind: DisplayHintKind) -> DisplayHint {
    DisplayHint {
        measure_index: HintMeasure(u16::try_from(measure).unwrap_or(u16::MAX)),
        track_id: track.map(|track| TrackId(u8::try_from(track.0).unwrap_or(u8::MAX))),
        kind,
    }
}
