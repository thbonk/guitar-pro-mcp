//
//   header.rs
//   guitar_pro_mcp::domain::music::header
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

//! What applies to a whole measure in all tracks.

use guitarpro::{DirectionSign, MeasureHeader, Song, TimeSignature, TripletFeel};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::names::{color_name, key_name};
use super::is_default;

pub(crate) const DEFAULT_MARKER_COLOR: i32 = 0xff0000;

/// The attributes of a measure that differ from the measure before, or that mark it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub(crate) struct HeaderForm {
    pub(crate) measure: usize,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) time_signature: Option<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) key: Option<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) tempo: Option<i32>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) triplet_feel: Option<TripletFeelForm>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) repeat_start: bool,
    /// How often the repeated section plays in total.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) repeat_end_plays: Option<u8>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) endings: Vec<u8>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) marker: Option<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) marker_color: Option<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) directions: Vec<DirectionForm>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) double_bar: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) free_time: bool,
    /// Kind and position in the measure.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) fermatas: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TripletFeelForm {
    None,
    Eighth,
    Sixteenth,
}

/// Signs and jumps, such as "D.S. al Coda".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DirectionForm {
    Coda,
    DoubleCoda,
    Segno,
    SegnoSegno,
    Fine,
    DaCapo,
    DaCapoAlCoda,
    DaCapoAlDoubleCoda,
    DaCapoAlFine,
    DaSegno,
    DaSegnoAlCoda,
    DaSegnoAlDoubleCoda,
    DaSegnoAlFine,
    DaSegnoSegno,
    DaSegnoSegnoAlCoda,
    DaSegnoSegnoAlDoubleCoda,
    DaSegnoSegnoAlFine,
    DaCoda,
    DaDoubleCoda,
}

const DIRECTIONS: [(DirectionForm, DirectionSign); 19] = [
    (DirectionForm::Coda, DirectionSign::Coda),
    (DirectionForm::DoubleCoda, DirectionSign::DoubleCoda),
    (DirectionForm::Segno, DirectionSign::Segno),
    (DirectionForm::SegnoSegno, DirectionSign::SegnoSegno),
    (DirectionForm::Fine, DirectionSign::Fine),
    (DirectionForm::DaCapo, DirectionSign::DaCapo),
    (DirectionForm::DaCapoAlCoda, DirectionSign::DaCapoAlCoda),
    (
        DirectionForm::DaCapoAlDoubleCoda,
        DirectionSign::DaCapoAlDoubleCoda,
    ),
    (DirectionForm::DaCapoAlFine, DirectionSign::DaCapoAlFine),
    (DirectionForm::DaSegno, DirectionSign::DaSegno),
    (DirectionForm::DaSegnoAlCoda, DirectionSign::DaSegnoAlCoda),
    (
        DirectionForm::DaSegnoAlDoubleCoda,
        DirectionSign::DaSegnoAlDoubleCoda,
    ),
    (DirectionForm::DaSegnoAlFine, DirectionSign::DaSegnoAlFine),
    (DirectionForm::DaSegnoSegno, DirectionSign::DaSegnoSegno),
    (
        DirectionForm::DaSegnoSegnoAlCoda,
        DirectionSign::DaSegnoSegnoAlCoda,
    ),
    (
        DirectionForm::DaSegnoSegnoAlDoubleCoda,
        DirectionSign::DaSegnoSegnoAlDoubleCoda,
    ),
    (
        DirectionForm::DaSegnoSegnoAlFine,
        DirectionSign::DaSegnoSegnoAlFine,
    ),
    (DirectionForm::DaCoda, DirectionSign::DaCoda),
    (DirectionForm::DaDoubleCoda, DirectionSign::DaDoubleCoda),
];

impl DirectionForm {
    fn new(sign: &DirectionSign) -> Option<Self> {
        let pair = DIRECTIONS.iter().find(|(_, known)| known == sign);
        pair.map(|(form, _)| *form)
    }

    pub(crate) fn sign(self) -> Option<DirectionSign> {
        let pair = DIRECTIONS.iter().find(|(form, _)| *form == self);
        pair.map(|(_, sign)| *sign)
    }
}

/// Such as `6/8`.
pub(crate) fn time_signature_name(signature: &TimeSignature) -> String {
    format!("{}/{}", signature.numerator, signature.denominator.value)
}

/// The measures at which something changes or is marked. The first measure is always one.
pub(crate) fn read_headers(song: &Song) -> Vec<HeaderForm> {
    let mut previous: Option<&MeasureHeader> = None;
    let mut changes = Vec::new();
    for (measure, header) in (1..).zip(&song.measure_headers) {
        let form = read_header(measure, header, previous, song.tempo.into());
        let unchanged = HeaderForm {
            measure,
            ..HeaderForm::default()
        };
        if form != unchanged {
            changes.push(form);
        }
        previous = Some(header);
    }
    changes
}

fn read_header(
    measure: usize,
    header: &MeasureHeader,
    previous: Option<&MeasureHeader>,
    first_tempo: i32,
) -> HeaderForm {
    let changed = |same: fn(&MeasureHeader, &MeasureHeader) -> bool| {
        previous.is_none_or(|previous| !same(previous, header))
    };
    let same_time = |a: &MeasureHeader, b: &MeasureHeader| {
        let (a, b) = (&a.time_signature, &b.time_signature);
        (a.numerator, a.denominator.value) == (b.numerator, b.denominator.value)
    };
    let feel = match header.triplet_feel {
        TripletFeel::None => TripletFeelForm::None,
        TripletFeel::Eighth => TripletFeelForm::Eighth,
        TripletFeel::Sixteenth => TripletFeelForm::Sixteenth,
    };
    let feel_changed = match previous {
        Some(previous) => previous.triplet_feel != header.triplet_feel,
        None => feel != TripletFeelForm::None,
    };
    HeaderForm {
        measure,
        time_signature: changed(same_time).then(|| time_signature_name(&header.time_signature)),
        key: changed(|a, b| a.key_signature == b.key_signature)
            .then(|| key_name(&header.key_signature)),
        tempo: match (header.tempo, previous) {
            (0, None) => Some(first_tempo),
            (0, Some(_)) => None,
            (tempo, _) => Some(tempo),
        },
        triplet_feel: feel_changed.then_some(feel),
        repeat_start: header.repeat_open,
        repeat_end_plays: u8::try_from(header.repeat_close)
            .ok()
            .map(|again| again + 1),
        endings: (1..=8u8)
            .filter(|ending| header.repeat_alternative & (1 << (ending - 1)) != 0)
            .collect(),
        marker: header.marker.as_ref().map(|marker| marker.title.clone()),
        marker_color: header
            .marker
            .as_ref()
            .filter(|marker| marker.color != DEFAULT_MARKER_COLOR)
            .map(|marker| color_name(marker.color)),
        directions: header
            .directions
            .iter()
            .filter_map(DirectionForm::new)
            .collect(),
        double_bar: header.double_bar,
        free_time: header.free_time,
        fermatas: header
            .fermatas
            .iter()
            .map(|(kind, position)| format!("{kind} at {position}"))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::test_songs;

    fn read(song: &Song) -> serde_json::Value {
        serde_json::to_value(read_headers(song)).unwrap()
    }

    #[test]
    fn lists_only_changes() {
        assert_eq!(
            read(&test_songs::band()),
            json!([
                {"measure": 1, "time_signature": "4/4", "key": "C major", "tempo": 120},
                {"measure": 5, "time_signature": "3/4", "key": "G major"},
            ])
        );
        assert_eq!(
            read(&test_songs::tempo_changes()),
            json!([
                {"measure": 1, "time_signature": "4/4", "key": "C major", "tempo": 120},
                {"measure": 3, "tempo": 90}, {"measure": 5, "tempo": 150}, {"measure": 8, "tempo": 100},
            ])
        );
    }

    #[test]
    fn lists_repeats_and_marks() {
        let mut song = test_songs::repeats();
        for header in &mut song.measure_headers[..3] {
            header.triplet_feel = TripletFeel::Eighth;
        }
        song.measure_headers[6].free_time = true;
        song.measure_headers[6].fermatas = vec![("Medium".to_owned(), "1/2".to_owned())];
        assert_eq!(
            read(&song),
            json!([
                {"measure": 1, "time_signature": "4/4", "key": "C major", "tempo": 120, "triplet_feel": "eighth", "marker": "Intro"},
                {"measure": 2, "repeat_start": true},
                {"measure": 4, "triplet_feel": "none", "repeat_end_plays": 2, "endings": [1]},
                {"measure": 5, "endings": [2]},
                {"measure": 6, "directions": ["segno"]},
                {"measure": 7, "free_time": true, "fermatas": ["Medium at 1/2"]},
                {"measure": 8, "directions": ["da_segno"], "double_bar": true},
            ])
        );
    }

    #[test]
    fn every_direction_has_its_own_form() {
        for (form, sign) in &DIRECTIONS {
            assert_eq!(format!("{form:?}"), format!("{sign:?}"));
            assert_eq!(DirectionForm::new(sign), Some(*form));
            assert_eq!(form.sign().as_ref(), Some(sign));
        }
    }
}
