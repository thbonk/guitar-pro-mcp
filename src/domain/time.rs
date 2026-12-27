//
//   time.rs
//   guitar_pro_mcp::domain::time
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

//! Lengths of beats and measures in ticks, 960 to a quarter note.

use std::cmp::Ordering;
use std::fmt;

use guitarpro::model::legacy::key_signature::Duration;
use guitarpro::{Beat, BeatStatus, TimeSignature};

/// Ticks of a quarter note, and where the crate places the first beat of a measure.
pub(crate) const QUARTER: i64 = 960;

/// Whether the beat consists of grace notes only and takes no time. Songs from `.gp` and `.gpx`
/// files have such beats; in memory, the grace duration 0 marks them.
pub(crate) fn is_grace_beat(beat: &Beat) -> bool {
    !beat.notes.is_empty()
        && beat.notes.iter().all(|note| {
            note.effect
                .grace
                .as_ref()
                .is_some_and(|grace| grace.duration == 0)
        })
}

/// The length of a duration, or 0 for one that does not exist.
pub(crate) fn duration_ticks(duration: &Duration) -> i64 {
    if duration.value == 0 || duration.tuplet_enters == 0 {
        return 0;
    }
    let plain = 4 * QUARTER / i64::from(duration.value);
    let dotted = if duration.double_dotted {
        plain * 7 / 4
    } else if duration.dotted {
        plain * 3 / 2
    } else {
        plain
    };
    dotted * i64::from(duration.tuplet_times) / i64::from(duration.tuplet_enters)
}

/// Ticks are multiplied by this for exact sums. It can be divided by all tuplets up to 13.
const SCALE: i64 = 360_360;

/// By how much beats are longer (positive) or shorter than their measure, in words such as "a
/// quarter note".
pub(crate) fn misfit(beats: &[Beat], signature: &TimeSignature) -> Option<(Ordering, String)> {
    let exact = |beat: &Beat| {
        let duration = &beat.duration;
        let plain = SCALE * 4 * QUARTER / i64::from(duration.value.max(1));
        let dotted = match (duration.dotted, duration.double_dotted) {
            (_, true) => plain * 7 / 4,
            (true, false) => plain * 3 / 2,
            (false, false) => plain,
        };
        match beat_ticks(beat) {
            0 => 0,
            _ => dotted * i64::from(duration.tuplet_times) / i64::from(duration.tuplet_enters),
        }
    };
    let filled: i64 = beats.iter().map(exact).sum();
    let difference = filled - SCALE * measure_ticks(signature);
    (difference != 0).then(|| (difference.cmp(&0), length_name(difference.abs())))
}

/// Names a length in scaled ticks.
fn length_name(length: i64) -> String {
    const NAMES: [&str; 8] = [
        "a whole",
        "a half",
        "a quarter",
        "an eighth",
        "a 16th",
        "a 32nd",
        "a 64th",
        "a 128th",
    ];
    let whole = SCALE * 4 * QUARTER;
    let mut left = length;
    let mut parts = Vec::new();
    for (power, name) in NAMES.iter().enumerate() {
        let plain = whole >> power;
        if left == plain * 3 / 2 {
            let name = name
                .replacen("a ", "a dotted ", 1)
                .replacen("an ", "a dotted ", 1);
            parts.push(format!("{name} note"));
            left = 0;
        } else if left >= plain {
            parts.push(format!("{name} note"));
            left -= plain;
        }
    }
    if left == 0 && parts.len() < 3 {
        return parts.join(" and ");
    }
    let quarters = Fraction::reduced(length, SCALE * QUARTER);
    format!("{quarters} of a quarter note")
}

/// Shown as `7/6`.
struct Fraction(i64, i64);

impl Fraction {
    fn reduced(numerator: i64, denominator: i64) -> Self {
        let (mut a, mut b) = (numerator, denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self(numerator / a, denominator / a)
    }
}

impl fmt::Display for Fraction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.0, self.1)
    }
}

/// How much of its measure a beat takes.
pub(crate) fn beat_ticks(beat: &Beat) -> i64 {
    if beat.status == BeatStatus::Empty || is_grace_beat(beat) {
        0
    } else {
        duration_ticks(&beat.duration)
    }
}

/// The length of a measure, or 0 for a time signature that does not exist.
pub(crate) fn measure_ticks(signature: &TimeSignature) -> i64 {
    match signature.denominator.value {
        0 => 0,
        value => i64::from(signature.numerator.max(0)) * 4 * QUARTER / i64::from(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_songs::{frets, header, note_attributes, rest};

    #[test]
    fn measures_durations_with_dots_and_tuplets() {
        let mut duration = frets(4, &[]).duration;
        assert_eq!(duration_ticks(&duration), 960);
        duration.dotted = true;
        assert_eq!(duration_ticks(&duration), 1440);
        duration.dotted = false;
        duration.double_dotted = true;
        assert_eq!(duration_ticks(&duration), 1680);
        duration.double_dotted = false;
        (duration.tuplet_enters, duration.tuplet_times) = (3, 2);
        assert_eq!(duration_ticks(&duration), 640);
        duration.tuplet_enters = 0;
        assert_eq!(duration_ticks(&duration), 0, "from a damaged file");
        duration.value = 0;
        assert_eq!(duration_ticks(&duration), 0);
    }

    #[test]
    fn names_what_is_missing_or_too_much() {
        let signature = header(4, 4).time_signature;
        let misfit = |beats: &[Beat]| misfit(beats, &signature);
        let quarters = |count: usize| vec![rest(4); count];
        assert_eq!(misfit(&quarters(4)), None);
        let less = |text: &str| Some((Ordering::Less, text.to_owned()));
        assert_eq!(misfit(&quarters(3)), less("a quarter note"));
        assert_eq!(misfit(&quarters(1)), less("a dotted half note"));
        let mut beats = quarters(3);
        beats.push(rest(16));
        assert_eq!(misfit(&beats), less("a dotted eighth note"));
        beats[3] = rest(128);
        assert_eq!(misfit(&beats), less("31/32 of a quarter note"));
        let mut triplet = rest(8);
        (
            triplet.duration.tuplet_enters,
            triplet.duration.tuplet_times,
        ) = (3, 2);
        beats[3] = triplet;
        assert_eq!(misfit(&beats), less("2/3 of a quarter note"));
        let long = misfit(&quarters(9)).unwrap();
        assert_eq!(
            long,
            (
                Ordering::Greater,
                "a whole note and a quarter note".to_owned()
            )
        );
    }

    #[test]
    fn measures_time_signatures() {
        assert_eq!(measure_ticks(&header(3, 4).time_signature), 2880);
        assert_eq!(measure_ticks(&header(6, 8).time_signature), 2880);
        assert_eq!(measure_ticks(&header(4, 0).time_signature), 0);
    }

    #[test]
    fn gives_no_time_to_grace_beats_and_empty_beats() {
        let (song, names) = note_attributes();
        let place = names.iter().position(|name| *name == "grace").unwrap();
        let mut beat = song.tracks[0].measures[place / 4].voices[0].beats[place % 4].clone();
        assert_eq!(beat_ticks(&beat), 960, "a grace note on a normal note");
        beat.notes[0].effect.grace.as_mut().unwrap().duration = 0;
        assert!(is_grace_beat(&beat));
        assert_eq!(beat_ticks(&beat), 0);
        let mut empty = rest(4);
        assert_eq!(beat_ticks(&empty), 960);
        empty.status = BeatStatus::Empty;
        assert_eq!(beat_ticks(&empty), 0);
    }
}
