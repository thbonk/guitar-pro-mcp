//
//   names.rs
//   guitar_pro_mcp::domain::names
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

//! Names of pitches, keys, instruments and tunings.

use guitarpro::KeySignature;
use guitarpro::audio::midi::CHANNEL_DEFAULT_NAMES;

use super::DomainError;

const PITCH_CLASSES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

const FIRST_PERCUSSION_KEY: i16 = 27;

/// Percussion keys of General MIDI Level 2, which include those of Level 1 (35 to 81).
const PERCUSSION: [&str; 61] = [
    "High Q",
    "Slap",
    "Scratch Push",
    "Scratch Pull",
    "Sticks",
    "Square Click",
    "Metronome Click",
    "Metronome Bell",
    "Acoustic Bass Drum",
    "Bass Drum",
    "Side Stick",
    "Acoustic Snare",
    "Hand Clap",
    "Electric Snare",
    "Low Floor Tom",
    "Closed Hi-Hat",
    "High Floor Tom",
    "Pedal Hi-Hat",
    "Low Tom",
    "Open Hi-Hat",
    "Low-Mid Tom",
    "Hi-Mid Tom",
    "Crash Cymbal 1",
    "High Tom",
    "Ride Cymbal 1",
    "Chinese Cymbal",
    "Ride Bell",
    "Tambourine",
    "Splash Cymbal",
    "Cowbell",
    "Crash Cymbal 2",
    "Vibraslap",
    "Ride Cymbal 2",
    "High Bongo",
    "Low Bongo",
    "Mute High Conga",
    "Open High Conga",
    "Low Conga",
    "High Timbale",
    "Low Timbale",
    "High Agogo",
    "Low Agogo",
    "Cabasa",
    "Maracas",
    "Short Whistle",
    "Long Whistle",
    "Short Guiro",
    "Long Guiro",
    "Claves",
    "High Wood Block",
    "Low Wood Block",
    "Mute Cuica",
    "Open Cuica",
    "Mute Triangle",
    "Open Triangle",
    "Shaker",
    "Jingle Bell",
    "Bell Tree",
    "Castanets",
    "Mute Surdo",
    "Open Surdo",
];

/// Key names from 7 flats to 7 sharps.
const MAJOR_KEYS: [&str; 15] = [
    "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#",
];
const MINOR_KEYS: [&str; 15] = [
    "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#", "G#", "D#", "A#",
];

/// Common tunings from string 1 on.
const TUNINGS: [(&str, &[&str]); 17] = [
    ("guitar standard", &["E4", "B3", "G3", "D3", "A2", "E2"]),
    ("guitar drop D", &["E4", "B3", "G3", "D3", "A2", "D2"]),
    (
        "guitar half step down",
        &["Eb4", "Bb3", "Gb3", "Db3", "Ab2", "Eb2"],
    ),
    (
        "guitar whole step down",
        &["D4", "A3", "F3", "C3", "G2", "D2"],
    ),
    ("guitar drop C", &["D4", "A3", "F3", "C3", "G2", "C2"]),
    ("guitar DADGAD", &["D4", "A3", "G3", "D3", "A2", "D2"]),
    ("guitar open D", &["D4", "A3", "F#3", "D3", "A2", "D2"]),
    ("guitar open G", &["D4", "B3", "G3", "D3", "G2", "D2"]),
    (
        "guitar 7-string",
        &["E4", "B3", "G3", "D3", "A2", "E2", "B1"],
    ),
    (
        "guitar 8-string",
        &["E4", "B3", "G3", "D3", "A2", "E2", "B1", "F#1"],
    ),
    ("bass standard", &["G2", "D2", "A1", "E1"]),
    ("bass drop D", &["G2", "D2", "A1", "D1"]),
    ("bass 5-string", &["G2", "D2", "A1", "E1", "B0"]),
    ("bass 6-string", &["C3", "G2", "D2", "A1", "E1", "B0"]),
    ("ukulele", &["A4", "E4", "C4", "G4"]),
    ("banjo open G", &["D4", "B3", "G3", "D3", "G4"]),
    ("mandolin", &["E5", "A4", "D4", "G3"]),
];

/// What plays a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Instrument {
    /// A General MIDI program from 0 to 127.
    Program(u8),
    Percussion,
}

/// The name of a MIDI pitch, such as `F#4`; `C4` is 60.
pub(crate) fn pitch_name(pitch: i32) -> String {
    let class = usize::try_from(pitch.rem_euclid(12)).unwrap_or(0);
    format!("{}{}", PITCH_CLASSES[class], pitch.div_euclid(12) - 1)
}

/// The MIDI pitch with this name.
///
/// # Errors
///
/// Fails if the name is not a pitch between C-1 and G9.
pub(crate) fn parse_pitch(name: &str) -> Result<i8, DomainError> {
    pitch_number(name).ok_or_else(|| {
        DomainError::Invalid(format!(
            "\"{name}\" is not a pitch. A pitch is a note name with an octave from C-1 to G9, such as E4, F#3 or Bb2; C4 is the middle C"
        ))
    })
}

fn pitch_number(name: &str) -> Option<i8> {
    let mut rest = name.trim().chars();
    let class = match rest.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = rest.as_str();
    let (shift, octave) = match (rest.strip_prefix('#'), rest.strip_prefix('b')) {
        (Some(octave), _) => (1, octave),
        (_, Some(octave)) => (-1, octave),
        _ => (0, rest),
    };
    let octave: i32 = octave
        .parse()
        .ok()
        .filter(|octave| (-1..=9).contains(octave))?;
    i8::try_from((octave + 1) * 12 + class + shift)
        .ok()
        .filter(|&pitch| pitch >= 0)
}

/// The name of a key, such as `F# minor`.
pub(crate) fn key_name(key: &KeySignature) -> String {
    let names = if key.is_minor { MINOR_KEYS } else { MAJOR_KEYS };
    let mode = if key.is_minor { "minor" } else { "major" };
    let name = usize::try_from(i32::from(key.key) + 7)
        .ok()
        .and_then(|index| names.get(index));
    match name {
        Some(name) => format!("{name} {mode}"),
        None if key.key > 0 => format!("{} sharps", key.key),
        None => format!("{} flats", i32::from(key.key).abs()),
    }
}

/// The key with this name.
///
/// # Errors
///
/// Fails if the name is unknown.
pub(crate) fn parse_key(name: &str) -> Result<KeySignature, DomainError> {
    let wanted = name.trim();
    for key in -7..=7 {
        for is_minor in [false, true] {
            let key = KeySignature { key, is_minor };
            if key_name(&key).eq_ignore_ascii_case(wanted) {
                return Ok(key);
            }
        }
    }
    Err(DomainError::Invalid(format!(
        "\"{name}\" is not a key. Valid keys are {} major and {} minor",
        MAJOR_KEYS.join(", "),
        MINOR_KEYS.join(", ")
    )))
}

/// The name of a General MIDI program, or its number if no name stands for it.
pub(crate) fn program_name(program: i32) -> String {
    let name = usize::try_from(program)
        .ok()
        .and_then(|program| CHANNEL_DEFAULT_NAMES.get(program));
    match name {
        // The crate gives two programs the same name; the name stands for the first one.
        Some(name) if first_program(name) == Some(program) => (*name).to_owned(),
        _ => program.to_string(),
    }
}

fn first_program(name: &str) -> Option<i32> {
    let index = CHANNEL_DEFAULT_NAMES
        .iter()
        .position(|other| *other == name)?;
    i32::try_from(index).ok()
}

/// The instrument with this General MIDI name or number, or `percussion`.
///
/// # Errors
///
/// Fails if the name fits no instrument, or more than one.
pub(crate) fn parse_instrument(name: &str) -> Result<Instrument, DomainError> {
    let wanted = name.trim().to_lowercase();
    if wanted == "percussion" {
        return Ok(Instrument::Percussion);
    }
    if let Ok(program @ 0..=127) = wanted.parse::<u8>() {
        return Ok(Instrument::Program(program));
    }
    let programs = || (0..=127u8).zip(CHANNEL_DEFAULT_NAMES.iter());
    let exact = programs().find(|(_, name)| name.to_lowercase() == wanted);
    if let Some((program, _)) = exact {
        return Ok(Instrument::Program(program));
    }
    let similar: Vec<_> = programs()
        .filter(|(_, name)| !wanted.is_empty() && name.to_lowercase().contains(&wanted))
        .collect();
    match similar.as_slice() {
        [(program, _)] => Ok(Instrument::Program(*program)),
        [] => Err(DomainError::Invalid(format!(
            "\"{name}\" is not an instrument. Use a General MIDI name such as \"Clean Guitar\" or \"Fingered Bass\", a program number from 0 to 127, or \"percussion\""
        ))),
        _ => {
            let similar = similar
                .iter()
                .map(|(program, name)| format!("{name} ({program})"));
            Err(DomainError::Invalid(format!(
                "\"{name}\" fits several instruments: {}",
                similar.collect::<Vec<_>>().join(", ")
            )))
        }
    }
}

/// The pitches of the tuning with this name, from string 1 on.
///
/// # Errors
///
/// Fails if the name is unknown.
pub(crate) fn parse_tuning(name: &str) -> Result<Vec<i8>, DomainError> {
    let wanted = name.trim();
    let tuning = TUNINGS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(wanted));
    if let Some((_, pitches)) = tuning {
        return pitches.iter().map(|pitch| parse_pitch(pitch)).collect();
    }
    let known = TUNINGS.map(|(known, _)| known).join(", ");
    Err(DomainError::Invalid(format!(
        "\"{name}\" is not a known tuning. Known are {known}. Any other tuning can be given as pitches from string 1 on, such as [\"E4\", \"B3\", \"G3\", \"D3\", \"A2\", \"D2\"]"
    )))
}

/// A `0xRRGGBB` value as text such as `#ff0000`.
pub(crate) fn color_name(color: i32) -> String {
    format!("#{:06x}", color & 0xff_ffff)
}

/// The `0xRRGGBB` value of a colour such as `#ff0000`.
///
/// # Errors
///
/// Fails if the text is not `#` and six hexadecimal digits.
pub(crate) fn parse_color(text: &str) -> Result<i32, DomainError> {
    text.strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .and_then(|digits| i32::from_str_radix(digits, 16).ok())
        .ok_or_else(|| DomainError::Invalid(format!("\"{text}\" is not a colour such as #ff0000")))
}

/// The General MIDI name of a percussion key.
pub(crate) fn percussion_name(key: i16) -> Option<&'static str> {
    let index = usize::try_from(key - FIRST_PERCUSSION_KEY).ok()?;
    PERCUSSION.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_percussion_keys() {
        let expected = [
            (27, "High Q"),
            (36, "Bass Drum"),
            (38, "Acoustic Snare"),
            (42, "Closed Hi-Hat"),
            (49, "Crash Cymbal 1"),
            (81, "Open Triangle"),
            (87, "Open Surdo"),
        ];
        for (key, name) in expected {
            assert_eq!(percussion_name(key), Some(name));
        }
        for unknown in [-1, 0, 26, 88] {
            assert_eq!(percussion_name(unknown), None);
        }
    }

    #[test]
    fn parses_colors() {
        assert_eq!(parse_color("#00Ff10").unwrap(), 0x00ff10);
        assert_eq!(color_name(0x00ff10), "#00ff10");
        for wrong in ["", "ff0000", "#ff00", "#+f0000", "red"] {
            assert!(
                parse_color(wrong)
                    .unwrap_err()
                    .to_string()
                    .contains("#ff0000")
            );
        }
    }

    #[test]
    fn names_and_parses_pitches() {
        for (name, pitch) in [
            ("C4", 60),
            ("E4", 64),
            ("F#4", 66),
            ("C-1", 0),
            ("G9", 127),
            ("B0", 23),
        ] {
            assert_eq!(pitch_name(pitch), name);
            assert_eq!(i32::from(parse_pitch(name).unwrap()), pitch);
        }
        assert_eq!(parse_pitch("Eb4").unwrap(), 63);
        assert_eq!(parse_pitch("cb4").unwrap(), 59);
        for wrong in ["", "H4", "E", "G#9", "Cb-1", "E44", "4"] {
            let error = parse_pitch(wrong).unwrap_err().to_string();
            assert!(error.contains("such as E4"), "{error}");
        }
    }

    #[test]
    fn names_and_parses_every_key() {
        assert_eq!(
            key_name(&KeySignature {
                key: 0,
                is_minor: true
            }),
            "A minor"
        );
        assert_eq!(
            key_name(&KeySignature {
                key: -1,
                is_minor: false
            }),
            "F major"
        );
        for key in -7..=7 {
            for is_minor in [false, true] {
                let key = KeySignature { key, is_minor };
                assert_eq!(parse_key(&key_name(&key)).unwrap(), key);
            }
        }
        assert_eq!(parse_key("f# MINOR").unwrap().key, 3);
        for wrong in ["", "C", "H major", "G# major", "C dorian"] {
            assert!(
                parse_key(wrong).unwrap_err().to_string().contains("major"),
                "{wrong}"
            );
        }
        assert_eq!(
            key_name(&KeySignature {
                key: 100,
                is_minor: false
            }),
            "100 sharps",
            "damaged"
        );
    }

    #[test]
    fn finds_instruments_by_name_and_number() {
        let program = |name| parse_instrument(name).unwrap();
        let program_of = |name: &str| match parse_instrument(name).unwrap() {
            Instrument::Program(program) => program,
            Instrument::Percussion => unreachable!(),
        };
        assert_eq!(program("Clean Guitar"), Instrument::Program(27));
        assert_eq!(program("fingered bass"), Instrument::Program(33));
        assert_eq!(program("30"), Instrument::Program(30));
        assert_eq!(program("Percussion"), Instrument::Percussion);
        assert_eq!(
            program("harpsi"),
            Instrument::Program(6),
            "a part that fits once"
        );
        let error = parse_instrument("guitar").unwrap_err().to_string();
        assert!(error.contains("Nylon Str Guitar (24)"), "{error}");
        let error = parse_instrument("kazoo").unwrap_err().to_string();
        assert!(
            error.contains("0 to 127") && error.contains("percussion"),
            "{error}"
        );
        assert!(parse_instrument("128").is_err());
        assert_eq!(program_name(27), "Clean Guitar");
        assert_eq!(program_name(500), "500");
        for program in 0..=127u8 {
            let name = program_name(program.into());
            assert_eq!(program_of(&name), program, "{name}");
        }
    }

    #[test]
    fn knows_common_tunings() {
        assert_eq!(
            parse_tuning("Guitar Standard").unwrap(),
            [64, 59, 55, 50, 45, 40]
        );
        assert_eq!(parse_tuning("bass standard").unwrap(), [43, 38, 33, 28]);
        for (name, pitches) in TUNINGS {
            assert_eq!(parse_tuning(name).unwrap().len(), pitches.len());
        }
        let error = parse_tuning("sitar").unwrap_err().to_string();
        assert!(
            error.contains("guitar drop D") && error.contains("[\"E4\", "),
            "{error}"
        );
    }
}
