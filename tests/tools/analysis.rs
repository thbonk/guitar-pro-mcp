//
//   analysis.rs
//   tools::analysis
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

//! The tools that analyse songs.

use guitarpro::{DirectionSign, Song};
use serde_json::{Value, json};

use super::measures::{open_gp, to_gp};
use super::tracks::{call, open};
use super::{TestServer, test_songs};

/// A guitar with these bars in 4/4.
fn guitar(bars: Vec<test_songs::Bar>) -> Song {
    let headers = vec![test_songs::header(4, 4); bars.len()];
    let track = test_songs::track("Guitar", &test_songs::GUITAR, 25, bars);
    test_songs::song("Guitar", headers, vec![track])
}

async fn pitches(server: &TestServer, measure: usize, beat: usize) -> Vec<String> {
    let arguments = json!({"track": 1, "from": measure, "count": 1, "pitches": true});
    let read = call(server, "read_measures", arguments).await.unwrap();
    let notes = read["measures"][0]["beats"][beat]["notes"].as_array();
    let notes = notes.unwrap().iter();
    let mut pitches: Vec<_> = notes.map(|note| note["pitch"].to_string()).collect();
    pitches.sort();
    pitches
}

/// The notes of an option of `find_positions` for `write_measures`.
fn written(notes: &Value) -> Vec<Value> {
    let notes = notes.as_array().unwrap().iter();
    notes
        .map(|note| json!({"string": note[0], "fret": note[1]}))
        .collect()
}

#[tokio::test]
async fn names_chords_and_keys() {
    let server = open(&test_songs::chords()).await;
    let harmony = call(&server, "analyze_harmony", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(
        harmony["chords"],
        json!([
            {"measure": 1, "beat": 1, "name": "Am"},
            {"measure": 2, "beat": 1, "name": "F"},
            {"measure": 3, "beat": 1, "name": "C"},
            {"measure": 4, "beat": 1, "name": "G"},
        ])
    );
    assert_eq!(harmony["keys"][0]["name"], "C major");
    assert_eq!(harmony["keys"][1]["name"], "A minor");
    assert_eq!(harmony["keys"][0]["coverage"], 1.0);
    let arguments = json!({"track": 1, "from": 3, "to": 4});
    let part = call(&server, "analyze_harmony", arguments).await.unwrap();
    assert_eq!(part["chords"][0]["measure"], 3);
    assert_eq!(part["chords"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn hears_the_capo_and_uncertain_chords() {
    let mut song = guitar(vec![vec![
        test_songs::strum(2, "Am"),
        test_songs::frets(2, &[(1, 1), (2, 1), (3, 1), (4, 0)]),
    ]]);
    song.tracks[0].offset = 2;
    let server = open(&song).await;
    let harmony = call(&server, "analyze_harmony", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(harmony["chords"][0]["name"], "Bm");
    assert_eq!(harmony["chords"][0].get("uncertain"), None);
    let cluster = guitar(vec![vec![test_songs::frets(
        1,
        &[(1, 0), (2, 6), (3, 11), (4, 1), (5, 3), (6, 3)],
    )]]);
    let server = open(&cluster).await;
    let harmony = call(&server, "analyze_harmony", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(harmony["chords"][0]["uncertain"], true);
}

#[tokio::test]
async fn finds_key_changes() {
    // C major, then E major, 4 measures each.
    let scale = |first: i16| -> Vec<test_songs::Bar> {
        let steps = [0, 2, 4, 5, 7, 9, 11, 12].map(|step| first + step);
        let bar = steps.map(|fret| test_songs::frets(8, &[(3, fret)]));
        vec![bar.to_vec(); 4]
    };
    let bars = [scale(5), scale(9)].concat();
    let server = open(&guitar(bars)).await;
    let harmony = call(&server, "analyze_harmony", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(
        harmony["key_changes"],
        json!([
            {"measure": 1, "keys": ["C major", "A minor"]},
            {"measure": 5, "keys": ["E major", "C# minor"]},
        ])
    );
    let arguments = json!({"track": 1, "from": 4});
    let part = call(&server, "analyze_harmony", arguments).await.unwrap();
    assert_eq!(part["key_changes"][1]["measure"], 5);
}

#[tokio::test]
async fn harmony_and_frets_need_a_suitable_track() {
    let server = open(&test_songs::band()).await;
    let error = call(&server, "analyze_harmony", json!({"track": 3})).await;
    assert!(error.unwrap_err().contains("pitched notes"));
    for (tool, arguments) in [
        ("analyze_playability", json!({"track": 3})),
        ("find_positions", json!({"track": 3, "measure": 1})),
        (
            "find_positions",
            json!({"track": 3, "measure": 1, "beat": 1}),
        ),
    ] {
        let error = call(&server, tool, arguments).await.unwrap_err();
        assert!(error.contains("fretted instrument"), "{error}");
    }
}

#[tokio::test]
async fn labels_sections() {
    let part = |seed: i16| (0..8).map(move |bar| test_songs::melody(seed + bar));
    // The two parts share neither rhythm nor pitches.
    let chorus = || {
        ["C", "G", "Am", "F", "C", "G", "F", "C"]
            .map(|name| vec![test_songs::strum(2, name), test_songs::strum(2, name)])
    };
    let bars: Vec<_> = part(0)
        .chain(chorus())
        .chain(part(0))
        .chain(chorus())
        .collect();
    let server = open(&guitar(bars)).await;
    let structure = call(&server, "analyze_structure", json!({})).await.unwrap();
    let sections = structure["sections"].as_array().unwrap();
    let labels: Vec<_> = sections.iter().map(|section| &section["label"]).collect();
    assert_eq!(labels, ["A", "B", "A", "B"]);
    let measures: Vec<_> = sections
        .iter()
        .map(|section| &section["measures"])
        .collect();
    assert_eq!(measures, ["1-8", "9-16", "17-24", "25-32"]);
    assert_eq!(structure["sections_from"], "equal lengths");
    assert_eq!(
        structure["tracks"][0]["labels"],
        json!(["A", "B", "A", "B"])
    );
    assert_eq!(structure["play_order"], json!(["1-32"]));
}

#[tokio::test]
async fn gives_the_play_order() {
    let mut song = guitar((0..8).map(test_songs::melody).collect());
    song.measure_headers[0].repeat_open = true;
    song.measure_headers[3].repeat_close = 1;
    let server = open(&song).await;
    let structure = call(&server, "analyze_structure", json!({})).await.unwrap();
    assert_eq!(structure["play_order"], json!(["1-4", "1-4", "5-8"]));
    assert_eq!(structure["written_measures"], 8);
    assert_eq!(structure["sounding_measures"], 12);
    assert_eq!(structure["sections_from"], "repeats");
    assert_eq!(
        structure["repeats"],
        json!([{"measures": "1-4", "plays": 2}])
    );
    let server = open(&test_songs::repeats()).await;
    let structure = call(&server, "analyze_structure", json!({})).await.unwrap();
    assert_eq!(structure["play_order"], json!(["1-4", "2-3", "5-8", "6-8"]));
    assert_eq!(
        structure["repeats"][0]["endings"],
        json!([{"measure": 4, "passes": [1]}, {"measure": 5, "passes": [2]}])
    );
    assert_eq!(structure["sections"][0]["name"], "Intro");
}

#[tokio::test]
async fn follows_a_coda() {
    let mut song = guitar((0..8).map(test_songs::melody).collect());
    song.measure_headers[1].directions = vec![DirectionSign::Segno];
    song.measure_headers[3].directions = vec![DirectionSign::DaCoda];
    song.measure_headers[5].directions = vec![DirectionSign::DaSegnoAlCoda];
    song.measure_headers[6].directions = vec![DirectionSign::Coda];
    let server = open(&song).await;
    let structure = call(&server, "analyze_structure", json!({})).await.unwrap();
    assert_eq!(structure["play_order"], json!(["1-6", "2-4", "7-8"]));
    assert_eq!(structure.get("notes"), None);
    song.measure_headers[5].directions = vec![DirectionSign::DaSegnoSegno];
    let server = open(&song).await;
    let structure = call(&server, "analyze_structure", json!({})).await.unwrap();
    let note = structure["notes"][0].as_str().unwrap();
    assert!(note.contains("jump"), "{note}");
}

#[tokio::test]
async fn lists_simile_marks() {
    let server = open_gp(&test_songs::simile_marks()).await;
    let structure = call(&server, "analyze_structure", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(
        structure["simile_marks"],
        json!([
            {"track": 1, "measures": "2-3", "repeat_measures": "1"},
            {"track": 1, "measures": "6-7", "repeat_measures": "4-5"},
        ])
    );
}

#[tokio::test]
async fn rates_a_track_and_finds_unplayable_shapes() {
    let mut bars: Vec<_> = (0..4).map(test_songs::melody).collect();
    let server = open(&guitar(bars.clone())).await;
    let easy = call(&server, "analyze_playability", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(easy["unplayable_shapes"], 0);
    bars[2] = vec![test_songs::frets(1, &[(1, 12), (3, 5), (6, 1)])];
    let server = open(&guitar(bars)).await;
    let hard = call(&server, "analyze_playability", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(hard["unplayable_shapes"], 1);
    assert_eq!(hard["unplayable_measures"], json!(["3"]));
    let hardest = &hard["hardest_measures"][0];
    assert_eq!(
        (&hardest["measure"], &hardest["unplayable"]),
        (&json!(3), &json!(true))
    );
    assert_eq!(hardest["widest_stretch_frets"], 11);
    assert!(hard["score"].as_f64() > easy["score"].as_f64());
}

#[tokio::test]
async fn suggests_a_fingering() {
    let server = open(&test_songs::chords()).await;
    let arguments = json!({"track": 1, "fingering_from": 2, "fingering_to": 3});
    let result = call(&server, "analyze_playability", arguments)
        .await
        .unwrap();
    let beats = result["fingering"].as_array().unwrap();
    let measures: Vec<_> = beats.iter().map(|beat| &beat["measure"]).collect();
    assert_eq!(measures, [2, 2, 3, 3]);
    let notes = beats[0]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 6);
    assert!(notes.contains(&json!([6, 1, 1])), "barre: {notes:?}");
    assert!(notes.contains(&json!([3, 2, 2])), "{notes:?}");
    let open = beats[2]["notes"].as_array().unwrap();
    assert!(open.contains(&json!([1, 0, 0])), "{open:?}");
    let error = call(
        &server,
        "analyze_playability",
        json!({"track": 1, "fingering_to": 3}),
    )
    .await
    .unwrap_err();
    assert!(error.contains("fingering_from"), "{error}");
}

#[tokio::test]
async fn finds_other_positions_of_a_chord() {
    let server = open(&test_songs::chords()).await;
    let arguments = json!({"track": 1, "measure": 3, "beat": 1});
    let found = call(&server, "find_positions", arguments).await.unwrap();
    assert_eq!(found["chord"], "C");
    let same = found["same_notes"].as_array().unwrap();
    assert!(same.len() > 1);
    let marked: Vec<_> = same
        .iter()
        .filter(|option| option["written"] == true)
        .collect();
    assert_eq!(marked.len(), 1);
    let mut notes = written(&marked[0]["notes"]);
    notes.sort_by_key(|note| note["string"].as_i64());
    let frets: Vec<_> = notes.iter().map(|note| &note["fret"]).collect();
    assert_eq!(frets, [0, 1, 0, 2, 3], "strings 1 to 5");
    assert!(!found["other_voicings"].as_array().unwrap().is_empty());
    let before = pitches(&server, 3, 0).await;
    for option in same.iter().filter(|option| option["unplayable"] != true) {
        let beats = json!([{"duration": 1, "notes": written(&option["notes"])}]);
        let arguments = json!({"track": 1, "measures": [{"measure": 3, "beats": beats}]});
        call(&server, "write_measures", arguments).await.unwrap();
        assert_eq!(pitches(&server, 3, 0).await, before, "{option}");
    }
}

#[tokio::test]
async fn converts_the_strings_of_a_banjo() {
    let bars = vec![vec![test_songs::frets(1, &[(1, 2), (2, 3), (3, 0)])]];
    let track = test_songs::track("Banjo", &[62, 59, 55, 50, 67], 105, bars);
    let song = test_songs::song("Banjo", vec![test_songs::header(4, 4)], vec![track]);
    let server = open(&song).await;
    let before = pitches(&server, 1, 0).await;
    let arguments = json!({"track": 1, "measure": 1, "beat": 1});
    let found = call(&server, "find_positions", arguments).await.unwrap();
    for option in found["same_notes"].as_array().unwrap() {
        let beats = json!([{"duration": 1, "notes": written(&option["notes"])}]);
        let arguments = json!({"track": 1, "measures": [{"measure": 1, "beats": beats}]});
        call(&server, "write_measures", arguments).await.unwrap();
        assert_eq!(pitches(&server, 1, 0).await, before, "{option}");
    }
}

#[tokio::test]
async fn finds_paths_for_a_passage() {
    let run = [
        (3, 5),
        (3, 7),
        (2, 5),
        (2, 8),
        (1, 5),
        (1, 8),
        (1, 5),
        (2, 8),
    ];
    let bar: Vec<_> = run.map(|note| test_songs::frets(8, &[note])).to_vec();
    let mut song = guitar(vec![bar.clone(), bar]);
    song.tracks[0].measures[0].voices[0].beats[0].notes[0]
        .effect
        .hammer = true;
    let server = open(&song).await;
    let arguments = json!({"track": 1, "measure": 1, "to_measure": 2});
    let found = call(&server, "find_positions", arguments).await.unwrap();
    assert_eq!(found["beats"].as_array().unwrap().len(), 16);
    assert_eq!(found["beats"][8], json!([2, 1]));
    let options = found["options"].as_array().unwrap();
    assert!(options.len() > 1);
    assert_eq!(options[0]["kind"], "best");
    let count = |name: &str| options.iter().filter(|option| option[name] == true).count();
    assert_eq!((count("written"), count("easiest")), (1, 1));
    for option in options {
        let notes = option["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 16);
        assert_eq!(
            notes[0][0][0], notes[1][0][0],
            "hammer-on stays on its string"
        );
        for (at, (string, fret)) in run.into_iter().enumerate() {
            let [placed_string, placed_fret] =
                [0, 1].map(|part| notes[at][0][part].as_i64().unwrap());
            let open =
                |string: i64| i64::from(test_songs::GUITAR[usize::try_from(string).unwrap() - 1]);
            let expected = open(string.into()) + i64::from(fret);
            assert_eq!(open(placed_string) + placed_fret, expected);
        }
    }
}

#[tokio::test]
async fn limits_the_length_of_a_passage() {
    let bar = vec![test_songs::strum(8, "F"); 8];
    let server = open(&guitar(vec![bar; 33])).await;
    let arguments = json!({"track": 1, "measure": 1, "to_measure": 33});
    let error = call(&server, "find_positions", arguments)
        .await
        .unwrap_err();
    assert!(error.contains("264") && error.contains("256"), "{error}");
    assert!(error.contains("shorter range"), "{error}");
    let arguments = json!({"track": 1, "measure": 1, "to_measure": 32});
    let found = call(&server, "find_positions", arguments).await.unwrap();
    let notes = found["options"][0]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 256);
}

#[tokio::test]
async fn refuses_beats_without_notes() {
    let bars = vec![vec![test_songs::rest(2), test_songs::frets(2, &[(1, 3)])]];
    let server = open(&guitar(bars)).await;
    for (arguments, expected) in [
        (json!({"track": 1, "measure": 1, "beat": 1}), "no notes"),
        (json!({"track": 1, "measure": 1, "beat": 5}), "beats 1 to 2"),
        (json!({"track": 1, "measure": 1, "voice": 3}), "voice 3"),
        (
            json!({"track": 1, "measure": 1, "beat": 1, "to_measure": 1}),
            "to_measure",
        ),
    ] {
        let error = call(&server, "find_positions", arguments)
            .await
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

/// Opens two songs in one server, the second one as `.gp`.
async fn open_two(song: &Song, other: &Song) -> TestServer {
    let server = open(song).await;
    server.write("other.gp", &to_gp(other));
    server
        .call("open_song", json!({"path": "other.gp"}))
        .await
        .unwrap();
    server
}

async fn compare(server: &TestServer) -> Value {
    call(server, "compare_songs", json!({"other": "song-2"}))
        .await
        .unwrap()
}

#[tokio::test]
async fn pairs_tracks_in_another_order_and_format() {
    let song = test_songs::band();
    let mut other = song.clone();
    other.tracks.swap(0, 1);
    for (number, track) in (1..).zip(&mut other.tracks) {
        track.number = number;
        track.name = format!("Track {number}");
    }
    let server = open_two(&song, &other).await;
    let result = compare(&server).await;
    assert_eq!(result["same"], true, "{result}");
    assert_eq!(
        result["tracks"],
        json!([
            {"track": 1, "other_track": 2, "same": true},
            {"track": 2, "other_track": 1, "same": true},
            {"track": 3, "other_track": 3, "same": true},
        ])
    );
}

#[tokio::test]
async fn finds_the_measure_with_another_note() {
    let song = test_songs::band();
    let mut other = song.clone();
    other.tracks[1].measures[6].voices[0].beats[0].notes[0].value += 1;
    let server = open_two(&song, &other).await;
    let result = compare(&server).await;
    assert_eq!(result["same"], false);
    assert_eq!(result["tracks"][0]["same"], true);
    assert_eq!(result["tracks"][2]["same"], true);
    assert_eq!(result["tracks"][1]["different_measures"], json!(["7"]));
    let error = call(&server, "compare_songs", json!({"other": "song-1"})).await;
    assert!(error.unwrap_err().contains("two different songs"));
}

#[tokio::test]
async fn finds_transposed_and_moved_measures() {
    let song = guitar((0..6).map(test_songs::melody).collect());
    let mut other = song.clone();
    for bar in [1, 2, 4] {
        for beat in &mut other.tracks[0].measures[bar].voices[0].beats {
            beat.notes[0].value += 2;
        }
    }
    let moved = &mut other.tracks[0].measures[5].voices[0].beats;
    for beat in moved {
        beat.notes[0].string = 4;
        beat.notes[0].value += 5;
    }
    other.measure_headers[3].time_signature.numerator = 3;
    other.measure_headers[4].time_signature.numerator = 4;
    let server = open_two(&song, &other).await;
    let result = compare(&server).await;
    let track = &result["tracks"][0];
    assert_eq!(track["different_measures"], json!(["2-3", "5-6"]));
    assert_eq!(
        track["transposed"],
        json!([{"semitones": 2, "measures": ["2-3", "5"]}])
    );
    assert_eq!(track["same_pitches"], json!(["6"]));
    assert_eq!(result["different_measure_attributes"], json!(["4-5"]));
}

#[tokio::test]
async fn lists_tracks_without_a_partner() {
    let song = test_songs::band();
    let mut other = song.clone();
    other.tracks.remove(1);
    let server = open_two(&song, &other).await;
    let result = compare(&server).await;
    assert_eq!(result["tracks_only_in_song"], json!([2]));
    assert_eq!(result.get("tracks_only_in_other"), None);
}

#[tokio::test]
async fn analyses_see_unsaved_changes_and_change_nothing() {
    let server = open_two(&test_songs::chords(), &test_songs::chords()).await;
    let c = test_songs::strum(1, "C").notes;
    let notes: Vec<_> = c
        .iter()
        .map(|note| json!({"string": note.string, "fret": note.value}))
        .collect();
    let measure = json!({"measure": 1, "beats": [{"duration": 1, "notes": notes}]});
    let arguments = json!({"track": 1, "measures": [measure]});
    call(&server, "write_measures", arguments).await.unwrap();
    let read = || {
        call(
            &server,
            "read_measures",
            json!({"track": 1, "pitches": true}),
        )
    };
    let before = read().await.unwrap();
    let harmony = call(&server, "analyze_harmony", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(harmony["chords"][0]["name"], "C");
    for (tool, arguments) in [
        ("analyze_structure", json!({})),
        (
            "analyze_playability",
            json!({"track": 1, "fingering_from": 1}),
        ),
        ("find_positions", json!({"track": 1, "measure": 1})),
        ("compare_songs", json!({"other": "song-2"})),
    ] {
        call(&server, tool, arguments).await.unwrap();
    }
    assert_eq!(read().await.unwrap(), before);
}
