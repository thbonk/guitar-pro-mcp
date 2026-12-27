//
//   words.rs
//   tools::words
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

//! The tools for chords and lyrics.

use guitarpro::Song;
use serde_json::{Value, json};

use super::tracks::{call, open, section};
use super::{TestServer, test_songs};

/// The value of an attribute for each beat of a track.
async fn attributes(server: &TestServer, track: usize, name: &str) -> Vec<Value> {
    let arguments = json!({"track": track});
    let read = call(server, "read_measures", arguments).await.unwrap();
    let entries = read["measures"].as_array().unwrap().iter();
    let beats = entries.flat_map(|entry| entry["beats"].as_array().cloned().unwrap_or_default());
    beats.map(|beat| beat[name].clone()).collect()
}

/// The first line of lyrics on each beat of a track, "" for none.
async fn syllables(server: &TestServer, track: usize) -> Vec<String> {
    let beats = attributes(server, track, "syllables").await;
    let first = beats
        .iter()
        .map(|lines| lines[0].as_str().unwrap_or_default());
    first.map(str::to_owned).collect()
}

/// 4 measures of 4 quarter notes on a guitar, 4 of 8 eighth notes on another one, and drums.
fn two_rhythms() -> Song {
    let quarters = (0..4).map(test_songs::melody).collect();
    let eighths = vec![
        (0..8)
            .map(|fret| test_songs::frets(8, &[(1, fret)]))
            .collect();
        4
    ];
    let drums = vec![vec![test_songs::frets(1, &[(1, 36)])]; 4];
    let tracks = vec![
        test_songs::track("Guitar", &test_songs::GUITAR, 25, quarters),
        test_songs::track("Voice", &test_songs::GUITAR, 52, eighths),
        test_songs::drums(drums),
    ];
    test_songs::song("Rhythms", vec![test_songs::header(4, 4); 4], tracks)
}

#[tokio::test]
async fn places_and_removes_chords() {
    let server = open(&two_rhythms()).await;
    let chords: Vec<_> = (1..)
        .zip(["Am", "F", "C", "G/B"])
        .map(|(measure, name)| json!({"measure": measure, "name": name}))
        .collect();
    let set = call(&server, "set_chords", json!({"track": 1, "chords": chords}))
        .await
        .unwrap();
    assert_eq!((&set["placed"], &set["removed"]), (&json!(4), &json!(0)));
    let shown = attributes(&server, 1, "chord").await;
    let names: Vec<_> = shown.iter().step_by(4).collect();
    assert_eq!(names, ["Am", "F", "C", "G/B"]);
    assert_eq!(shown.iter().filter(|name| name.is_string()).count(), 4);
    let chords = json!([{"measure": 1}, {"measure": 2, "beat": 3, "name": "Dm7"}]);
    let set = call(&server, "set_chords", json!({"track": 1, "chords": chords}))
        .await
        .unwrap();
    assert_eq!((&set["placed"], &set["removed"]), (&json!(1), &json!(1)));
    let shown = attributes(&server, 1, "chord").await;
    assert_eq!((&shown[0], &shown[6]), (&Value::Null, &json!("Dm7")));
    let set = call(&server, "set_chords", json!({"track": 1, "clear": true}))
        .await
        .unwrap();
    assert_eq!(set["removed"], 4);
    assert!(
        attributes(&server, 1, "chord")
            .await
            .iter()
            .all(Value::is_null)
    );
}

#[tokio::test]
async fn refuses_wrong_chords() {
    let server = open(&two_rhythms()).await;
    let good = json!({"measure": 1, "name": "Am"});
    for (track, chord, expected) in [
        (1, json!({"measure": 2, "name": "Cfoo"}), "chords[1]"),
        (1, json!({"measure": 2, "name": "Cfoo"}), "maj7"),
        (
            2,
            json!({"measure": 3, "beat": 9, "name": "C"}),
            "beats 1 to 8",
        ),
        (1, json!({"measure": 5, "name": "C"}), "measures 1 to 4"),
        (1, json!({"measure": 1, "voice": 2, "name": "C"}), "voice 2"),
        (
            1,
            json!({"measure": 1, "name": "C", "frets": [0, 1, 0, 2, 3]}),
            "6 strings",
        ),
        (
            1,
            json!({"measure": 1, "name": "C", "frets": [0, 1, 0, 2, 3, 99]}),
            "99",
        ),
        (
            1,
            json!({"measure": 1, "frets": [0, 1, 0, 2, 3, null]}),
            "name",
        ),
        (3, json!({"measure": 1, "name": "C"}), "percussion"),
    ] {
        let arguments = json!({"track": track, "chords": [good, chord]});
        let error = call(&server, "set_chords", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }
    assert!(
        attributes(&server, 1, "chord")
            .await
            .iter()
            .all(Value::is_null)
    );
}

#[tokio::test]
async fn chord_diagrams_survive_saving() {
    let mut song = two_rhythms();
    song.tracks[1].strings = vec![(1, 62), (2, 59), (3, 55), (4, 50), (5, 67)]; // banjo
    let server = open(&song).await;
    let chord = json!({"measure": 1, "name": "Am", "frets": [0, 1, 2, 2, 0, null]});
    let barre = json!({"measure": 2, "name": "C#m", "frets": [9, 9, 9, 11, 11, 9]});
    let arguments = json!({"track": 1, "chords": [chord, barre]});
    call(&server, "set_chords", arguments).await.unwrap();
    let chord = json!({"measure": 1, "name": "C", "frets": [2, 1, 0, 2, null]});
    call(
        &server,
        "set_chords",
        json!({"track": 2, "chords": [chord]}),
    )
    .await
    .unwrap();
    let expected = json!([
        {"track": 1, "chord": "Am", "first_fret": 1, "frets": [0, 1, 2, 2, 0, null]},
        {"track": 1, "chord": "C#m", "first_fret": 9, "frets": [9, 9, 9, 11, 11, 9]},
        {"track": 2, "chord": "C", "first_fret": 1, "frets": [2, 1, 0, 2, null]},
    ]);
    assert_eq!(section(&server, "chord_diagrams").await, expected);
    for path in ["new.gp5", "new.gp"] {
        call(&server, "save_song", json!({"path": path}))
            .await
            .unwrap();
        let opened = server
            .call("open_song", json!({"path": path}))
            .await
            .unwrap();
        let arguments = json!({"song": opened["song"], "sections": ["chord_diagrams"]});
        let read = server.call("read_song", arguments).await.unwrap();
        assert_eq!(read["chord_diagrams"], expected, "{path}");
    }
}

#[tokio::test]
async fn puts_syllables_on_notes() {
    let mut song = two_rhythms();
    song.tracks[0].measures[1].voices[0].beats[3] = test_songs::rest(4);
    let server = open(&song).await;
    let line = json!({"text": "Hel-lo world", "from_measure": 2});
    let set = call(&server, "set_lyrics", json!({"track": 1, "lines": [line]}))
        .await
        .unwrap();
    assert_eq!(set, json!({"song": "song-1", "track": 1, "placed": 3}));
    let shown = syllables(&server, 1).await;
    assert_eq!(shown[4..8], ["Hel-", "lo", "world", ""]);
    let second = json!({"line": 2, "text": "one two", "from_measure": 1});
    call(
        &server,
        "set_lyrics",
        json!({"track": 1, "lines": [second]}),
    )
    .await
    .unwrap();
    assert_eq!(
        syllables(&server, 1).await[4],
        "Hel-",
        "the other line stays"
    );
    call(
        &server,
        "set_lyrics",
        json!({"track": 1, "lines": [{"text": ""}]}),
    )
    .await
    .unwrap();
    let lyrics = section(&server, "lyrics").await;
    assert_eq!(
        lyrics,
        json!([{"track": 1, "line": 2, "from_measure": 1, "text": "one two"}])
    );
    assert!(syllables(&server, 1).await.iter().all(String::is_empty));
}

#[tokio::test]
async fn says_which_syllables_have_no_note() {
    let server = open(&two_rhythms()).await;
    let line = json!({"text": "a b c d e f g-h i j", "from_measure": 3});
    let set = call(&server, "set_lyrics", json!({"track": 1, "lines": [line]}))
        .await
        .unwrap();
    assert_eq!(set["placed"], 8);
    assert!(
        set["notes"][0]
            .as_str()
            .unwrap()
            .contains("line 1: 2 syllables"),
        "{set}"
    );
    for (line, expected) in [
        (json!({"line": 6, "text": "a"}), "1 to 5"),
        (json!({"text": "a", "from_measure": 5}), "measures 1 to 4"),
    ] {
        let error = call(&server, "set_lyrics", json!({"track": 1, "lines": [line]})).await;
        let error = error.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn copies_lyrics_to_another_rhythm() {
    let server = open(&two_rhythms()).await;
    let line = json!({"text": "ex-am-ple of a line with words"});
    call(&server, "set_lyrics", json!({"track": 2, "lines": [line]}))
        .await
        .unwrap();
    let copied = call(&server, "copy_lyrics", json!({"from": 2, "to": [1]}))
        .await
        .unwrap();
    assert_eq!(
        copied["tracks"],
        json!([{"track": 1, "copied": 8, "joined": 4, "dropped": 0}])
    );
    assert_eq!(
        syllables(&server, 1).await[..4],
        ["ex-am-", "ple of", "a line", "with words"]
    );
    for (arguments, expected) in [
        (json!({"from": 3, "to": [1]}), "track 3 has no lyrics"),
        (json!({"from": 2, "to": [2]}), "track 2"),
        (json!({"from": 2, "to": [3]}), "percussion"),
        (json!({"from": 2, "to": [1, 1]}), "twice"),
        (json!({"from": 2, "to": []}), "at least one"),
    ] {
        let error = call(&server, "copy_lyrics", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
