//
//   measures.rs
//   tools::measures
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

//! The tools for measures and notes.

use guitarpro::Song;
use serde_json::{Value, json};

use super::tracks::{call, open, overview};
use super::{TestServer, test_songs};

/// The bytes of a `.gp` file.
pub(super) fn to_gp(song: &Song) -> Vec<u8> {
    let mut song = song.clone();
    // The file format lists the strings from the lowest to the highest.
    for track in song
        .tracks
        .iter_mut()
        .filter(|track| !track.percussion_track)
    {
        let count = i8::try_from(track.strings.len()).unwrap();
        track.strings.reverse();
        for (number, string) in (1..).zip(&mut track.strings) {
            string.0 = number;
        }
        let voices = track.measures.iter_mut().flat_map(|bar| &mut bar.voices);
        for beat in voices.flat_map(|voice| &mut voice.beats) {
            for note in &mut beat.notes {
                note.string = count + 1 - note.string;
            }
        }
    }
    song.write_gp().unwrap()
}

/// Opens a song as `.gp`, which keeps simile marks and all voices.
pub(super) async fn open_gp(song: &Song) -> TestServer {
    let server = TestServer::start().await;
    server.write("song.gp", &to_gp(song));
    let opened = server.call("open_song", json!({"path": "song.gp"})).await;
    opened.unwrap();
    server
}

/// All entries of a track, as `read_measures` returns them.
async fn read(server: &TestServer, track: usize) -> Vec<Value> {
    let arguments = json!({"track": track, "count": 32});
    let read = call(server, "read_measures", arguments).await.unwrap();
    read["measures"].as_array().unwrap().clone()
}

async fn changes(server: &TestServer) -> Value {
    overview(server).await["measure_changes"].take()
}

/// Entries without their measure numbers.
fn music(entries: &[Value]) -> Vec<Value> {
    let mut entries = entries.to_vec();
    for entry in &mut entries {
        entry.as_object_mut().unwrap().remove("measure");
    }
    entries
}

fn riff() -> Value {
    let beats = (0..8).map(|fret| json!({"duration": 8, "notes": [{"string": 2, "fret": fret}]}));
    Value::from_iter(beats)
}

#[tokio::test]
async fn inserts_empty_measures() {
    let server = open(&test_songs::band()).await;
    let before = read(&server, 1).await;
    let inserted = call(&server, "insert_measures", json!({"before": 5, "count": 2})).await;
    assert_eq!(
        inserted.unwrap(),
        json!({"song": "song-1", "inserted": [5, 6], "measures": 10})
    );
    let after = read(&server, 1).await;
    assert_eq!(after[4], json!({"measure": 5, "rest": true}));
    assert_eq!(after[5], json!({"measure": 6, "rest": true}));
    assert_eq!(music(&after[6..]), music(&before[4..]));
    assert_eq!(after[..4], before[..4]);
    let song = overview(&server).await;
    assert_eq!(song["measure_changes"][1]["measure"], 5);
    assert_eq!(song["measure_changes"][1]["time_signature"], "3/4");
    let at_end = call(&server, "insert_measures", json!({})).await.unwrap();
    assert_eq!(at_end["inserted"], json!([11, 11]));
    assert_eq!(
        read(&server, 3).await.len(),
        11,
        "all tracks have the new measures"
    );
    for (arguments, expected) in [
        (json!({"before": 12}), "measures 1 to 11"),
        (json!({"count": 0}), "at least 1"),
        (json!({"count": 5000}), "2000"),
        (json!({"copy_to": 3}), "copy_from"),
        (json!({"copy_from": 3, "copy_to": 2}), "measure 3"),
    ] {
        let error = call(&server, "insert_measures", arguments)
            .await
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn inserts_copies() {
    let server = open(&test_songs::band()).await;
    let before = [
        read(&server, 1).await,
        read(&server, 2).await,
        read(&server, 3).await,
    ];
    let copied = call(
        &server,
        "insert_measures",
        json!({"copy_from": 1, "copy_to": 4, "count": 2}),
    );
    assert_eq!(copied.await.unwrap()["inserted"], json!([9, 16]));
    for (track, before) in (1..).zip(before) {
        let after = read(&server, track).await;
        assert_eq!(after[..8], before);
        assert_eq!(music(&after[8..12]), music(&before[..4]));
        assert_eq!(music(&after[12..]), music(&before[..4]));
    }
    let changes = changes(&server).await;
    assert_eq!(changes[2]["measure"], 9);
    assert_eq!(changes[2]["time_signature"], "4/4");
}

#[tokio::test]
async fn copies_play_at_their_tempo() {
    let server = open_gp(&test_songs::tempo_changes()).await;
    // The tempo is 120, 90 from measure 3, 150 from measure 5 and 100 from measure 8.
    let arguments = json!({"before": 7, "copy_from": 4});
    call(&server, "insert_measures", arguments).await.unwrap();
    let changes = changes(&server).await;
    let changes = changes.as_array().unwrap().iter();
    let tempos: Vec<_> = changes
        .map(|change| {
            (
                change["measure"].as_u64().unwrap(),
                change["tempo"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        tempos,
        [(1, 120), (3, 90), (5, 150), (7, 90), (8, 150), (9, 100)]
    );
}

#[tokio::test]
async fn structural_changes_keep_the_music_of_simile_marks() {
    let server = open_gp(&test_songs::simile_marks()).await;
    call(&server, "insert_measures", json!({"before": 3}))
        .await
        .unwrap();
    let after = read(&server, 1).await;
    assert_eq!(after[1]["simile_mark"], "Simple");
    assert_eq!(after[2]["rest"], true);
    assert_eq!(
        after[3]["beats"], after[0]["beats"],
        "not the empty measure"
    );
    assert_eq!(after[6]["simile_mark"], "FirstOfDouble");
    call(&server, "remove_measures", json!({"from": 5}))
        .await
        .unwrap();
    let after = read(&server, 1).await;
    assert!(after[5]["beats"].is_array() && after[6]["beats"].is_array());
}

#[tokio::test]
async fn removes_measures() {
    let server = open_gp(&test_songs::tempo_changes()).await;
    let removed = call(&server, "remove_measures", json!({"from": 5}))
        .await
        .unwrap();
    assert_eq!(removed, json!({"song": "song-1", "measures": 7}));
    let changes = changes(&server).await;
    assert_eq!(changes[2], json!({"measure": 5, "tempo": 150}));
    call(&server, "remove_measures", json!({"from": 1, "to": 2}))
        .await
        .unwrap();
    let song = overview(&server).await;
    assert_eq!((&song["tempo"], &song["measures"]), (&json!(90), &json!(5)));
    let error = call(&server, "remove_measures", json!({"from": 1, "to": 5}))
        .await
        .unwrap_err();
    assert!(error.contains("at least one measure"), "{error}");
    assert_eq!(overview(&server).await["measures"], 5);
}

#[tokio::test]
async fn warns_about_incomplete_repeats() {
    let server = open(&test_songs::repeats()).await;
    let removed = call(&server, "remove_measures", json!({"from": 4}))
        .await
        .unwrap();
    let notes = removed["notes"].to_string();
    assert!(
        notes.contains("repeat") && notes.contains("incomplete"),
        "{notes}"
    );
    let server = open(&test_songs::repeats()).await;
    let removed = call(&server, "remove_measures", json!({"from": 2, "to": 5}))
        .await
        .unwrap();
    assert_eq!(removed["notes"], Value::Null, "the whole repeat is gone");
}

#[tokio::test]
async fn updates_measures() {
    let server = open_gp(&test_songs::tempo_changes()).await;
    let arguments = json!({"changes": [
        {"from": 1, "to": 4, "repeat_start": true, "repeat_end_plays": 2, "marker": "Verse", "tempo": 80},
        {"from": 4, "endings": [1]},
        {"from": 5, "endings": [2], "key": "G major", "double_bar": true, "free_time": true},
        {"from": 6, "to": 7, "triplet_feel": "eighth", "directions": ["segno"], "tempo": 60},
        {"from": 1, "marker_color": "#0000ff"},
    ]});
    let updated = call(&server, "update_measures", arguments).await.unwrap();
    let expected = json!([
        {"measure": 1, "time_signature": "4/4", "key": "C major", "tempo": 80, "repeat_start": true,
         "marker": "Verse", "marker_color": "#0000ff"},
        {"measure": 4, "repeat_end_plays": 2, "endings": [1]},
        {"measure": 5, "key": "G major", "tempo": 150, "endings": [2], "double_bar": true, "free_time": true},
        {"measure": 6, "key": "C major", "tempo": 60, "triplet_feel": "eighth", "directions": ["segno"]},
        {"measure": 8, "tempo": 100, "triplet_feel": "none"},
    ]);
    assert_eq!(updated["measure_changes"], expected);
    let saved = call(&server, "save_song", json!({"path": "new.gp"}))
        .await
        .unwrap();
    // The crate does not write these two to `.gp` files.
    let lost: Vec<_> = saved["lost"]
        .as_array()
        .unwrap()
        .iter()
        .map(|loss| &loss["what"])
        .collect();
    assert_eq!(lost, ["marker_color", "triplet_feel"]);
    let saved = server
        .call("open_song", json!({"path": "new.gp"}))
        .await
        .unwrap();
    let saved = server
        .call("read_song", json!({"song": saved["song"]}))
        .await
        .unwrap();
    let mut stored = expected;
    for (index, property) in [
        (0, "marker_color"),
        (3, "triplet_feel"),
        (4, "triplet_feel"),
    ] {
        stored[index].as_object_mut().unwrap().remove(property);
    }
    assert_eq!(saved["measure_changes"], stored);
    let arguments = json!({"changes": [{"from": 1, "to": 5, "repeat_start": false, "repeat_end_plays": 0,
        "endings": [], "marker": ""}, {"from": 4, "repeat_end_plays": 0}]});
    let updated = call(&server, "update_measures", arguments).await.unwrap();
    assert_eq!(
        updated["measure_changes"][0],
        json!({"measure": 1, "time_signature": "4/4", "key": "C major", "tempo": 80})
    );
    assert_eq!(updated["measure_changes"][1]["measure"], 5);
}

#[tokio::test]
async fn refuses_wrong_measure_properties() {
    let server = open(&test_songs::band()).await;
    for (change, expected) in [
        (json!({"from": 9}), "measures 1 to 8"),
        (json!({"from": 3, "to": 2}), "measure 3"),
        (json!({"from": 1, "tempo": 0}), "1 to 999"),
        (json!({"from": 1, "key": "H major"}), "H major"),
        (json!({"from": 1, "time_signature": "4/5"}), "4/5"),
        (json!({"from": 1, "endings": [9]}), "1 to 8"),
        (json!({"from": 1, "repeat_end_plays": 1}), "2 to 100"),
        (json!({"from": 2, "marker_color": "#ff0000"}), "marker"),
    ] {
        let error = call(&server, "update_measures", json!({"changes": [change]}))
            .await
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn a_new_time_signature_must_fit_the_beats() {
    let server = open(&test_songs::band()).await;
    call(&server, "insert_measures", json!({"before": 1}))
        .await
        .unwrap();
    let change = |measure: usize| json!([{"from": measure, "time_signature": "3/4"}]);
    let error = call(&server, "update_measures", json!({"changes": change(2)}))
        .await
        .unwrap_err();
    assert!(
        error.contains("track 1") && error.contains("measure 2"),
        "{error}"
    );
    call(&server, "update_measures", json!({"changes": change(1)}))
        .await
        .unwrap();
    let error = call(
        &server,
        "write_measures",
        json!({"track": 1, "measures": [{"measure": 1, "beats": riff()}]}),
    );
    assert!(
        error.await.is_err(),
        "a silent measure adapts to the time signature"
    );
    let arguments = json!({"changes": change(2), "allow_incomplete": true});
    call(&server, "update_measures", arguments).await.unwrap();
}

#[tokio::test]
async fn writes_a_riff() {
    let server = open(&test_songs::band()).await;
    let before = [read(&server, 1).await, read(&server, 2).await];
    let arguments = json!({"track": 1, "measures": [{"measure": 1, "beats": riff()}]});
    let written = call(&server, "write_measures", arguments).await.unwrap();
    assert_eq!(written, json!({"song": "song-1", "track": 1, "written": 1}));
    let after = read(&server, 1).await;
    assert_eq!(after[0], json!({"measure": 1, "voice": 1, "beats": riff()}));
    assert_eq!(after[1..], before[0][1..]);
    assert_eq!(read(&server, 2).await, before[1]);
}

#[tokio::test]
async fn writes_all_measures_or_none() {
    let server = open(&test_songs::band()).await;
    let before = read(&server, 1).await;
    let mut measures: Vec<_> = (1..=4)
        .map(|bar| json!({"measure": bar, "beats": riff()}))
        .collect();
    measures.push(json!({"measure": 5, "beats": []}));
    measures[2]["beats"][3]["notes"][0]["string"] = json!(7);
    let error = call(
        &server,
        "write_measures",
        json!({"track": 1, "measures": measures}),
    )
    .await
    .unwrap_err();
    assert!(error.contains("measure 3, voice 1, beat 4"), "{error}");
    assert!(error.contains("strings 1 to 6"), "{error}");
    assert_eq!(read(&server, 1).await, before);
}

#[tokio::test]
async fn beats_must_fill_the_measure() {
    let server = open(&test_songs::band()).await;
    let write = async |beats: Value, incomplete: bool| {
        let measures = json!([{"measure": 1, "beats": beats}]);
        let arguments = json!({"track": 1, "measures": measures, "allow_incomplete": incomplete});
        call(&server, "write_measures", arguments).await
    };
    let quarters = |count: usize| Value::from_iter(vec![json!({"duration": 4}); count]);
    let error = write(quarters(3), false).await.unwrap_err();
    assert!(error.contains("measure 1, voice 1"), "{error}");
    assert!(error.contains("a quarter note is missing"), "{error}");
    let error = write(quarters(6), false).await.unwrap_err();
    assert!(error.contains("a half note too long"), "{error}");
    let mut dotted = quarters(4);
    dotted[0]["dots"] = json!(1);
    let error = write(dotted.clone(), false).await.unwrap_err();
    assert!(error.contains("an eighth note too long"), "{error}");
    dotted[1]["duration"] = json!(8);
    write(dotted, false).await.unwrap();
    let triplets = vec![json!({"duration": 8, "tuplet": {"notes": 3, "in_time_of": 2}}); 12];
    write(Value::from_iter(triplets), false).await.unwrap();
    let septuplets = vec![json!({"duration": 16, "tuplet": {"notes": 7, "in_time_of": 4}}); 28];
    write(Value::from_iter(septuplets), false).await.unwrap();
    write(quarters(3), true).await.unwrap();
    let arguments = json!({"track": 1, "measures": [
        {"measure": 1, "beats": [{"duration": 1}]}, {"measure": 1, "voice": 1, "beats": []}]});
    let error = call(&server, "write_measures", arguments)
        .await
        .unwrap_err();
    assert!(
        error.contains("measure 1, voice 1") && error.contains("twice"),
        "{error}"
    );
}

#[tokio::test]
async fn writes_and_clears_voices() {
    let server = open_gp(&test_songs::band()).await;
    let bass = json!([{"duration": 1, "notes": [{"string": 6, "fret": 0}]}]);
    let write = async |measure: usize, voice: usize, beats: &Value| {
        let measures = json!([{"measure": measure, "voice": voice, "beats": beats}]);
        call(
            &server,
            "write_measures",
            json!({"track": 1, "measures": measures}),
        )
        .await
    };
    let first = read(&server, 1).await[0].clone();
    write(1, 2, &bass).await.unwrap();
    let after = read(&server, 1).await;
    assert_eq!(after[0], first);
    assert_eq!(after[1], json!({"measure": 1, "voice": 2, "beats": bass}));
    write(1, 1, &json!([])).await.unwrap();
    let after = read(&server, 1).await;
    assert_eq!(
        after[0],
        json!({"measure": 1, "voice": 1, "beats": [{"duration": 1}]})
    );
    assert_eq!(after[1]["voice"], 2);
    write(1, 2, &json!([])).await.unwrap();
    assert_eq!(
        read(&server, 1).await[0],
        json!({"measure": 1, "rest": true})
    );
    assert!(write(1, 5, &bass).await.unwrap_err().contains("1 to 4"));
}

#[tokio::test]
async fn ties_hold_the_note_before() {
    let server = open(&test_songs::band()).await;
    let write = async |beats: Value| {
        let measures = json!([{"measure": 2, "beats": beats}]);
        call(
            &server,
            "write_measures",
            json!({"track": 1, "measures": measures}),
        )
        .await
    };
    let tie = |string: usize| json!({"duration": 2, "notes": [{"string": string, "tie": true}]});
    // Measure 1 ends with string 1 at fret 3 and string 6 at fret 3.
    write(json!([tie(1), tie(1)])).await.unwrap();
    let after = read(&server, 1).await;
    assert_eq!(
        after[1]["beats"][1]["notes"],
        json!([{"string": 1, "fret": 3, "tie": true}])
    );
    let error = write(json!([tie(5), tie(1)])).await.unwrap_err();
    assert!(
        error.contains("beat 1") && error.contains("string 5"),
        "{error}"
    );
    let mut wrong = tie(1);
    wrong["notes"][0]["fret"] = json!(7);
    let error = write(json!([wrong, tie(1)])).await.unwrap_err();
    assert!(error.contains("fret 3"), "{error}");
}

#[tokio::test]
async fn a_tempo_change_at_the_start_belongs_to_the_measure() {
    let server = open(&test_songs::band()).await;
    let beats = json!([{"duration": 1, "change": {"tempo": 90}}]);
    let arguments = json!({"track": 1, "measures": [{"measure": 2, "beats": beats}]});
    let error = call(&server, "write_measures", arguments)
        .await
        .unwrap_err();
    assert!(error.contains("update_measures"), "{error}");
    let beats = json!([{"duration": 2}, {"duration": 2, "change": {"tempo": 90}}]);
    let arguments = json!({"track": 1, "measures": [{"measure": 2, "beats": beats}]});
    call(&server, "write_measures", arguments).await.unwrap();
    assert_eq!(read(&server, 1).await[1]["beats"], beats);
}

#[tokio::test]
async fn written_syllables_appear_in_the_lyrics() {
    let server = open_gp(&test_songs::lyrics()).await;
    let mut beats = read(&server, 1).await[1]["beats"].clone();
    beats[3]["syllables"] = json!(["now"]);
    let arguments = json!({"track": 1, "measures": [{"measure": 2, "beats": beats}]});
    call(&server, "write_measures", arguments).await.unwrap();
    let lyrics = super::tracks::section(&server, "lyrics").await;
    assert_eq!(lyrics[0]["text"], "Hel-lo world now");
}

#[tokio::test]
async fn writing_next_to_simile_marks() {
    let server = open_gp(&test_songs::simile_marks()).await;
    let arguments = json!({"track": 1, "measures": [{"measure": 1, "beats": riff()}]});
    let written = call(&server, "write_measures", arguments).await.unwrap();
    let notes = written["notes"].to_string();
    assert!(
        notes.contains("simile") && notes.contains("2, 3"),
        "{notes}"
    );
    let arguments = json!({"track": 1, "measures": [{"measure": 2, "voice": 2, "beats": riff()}]});
    call(&server, "write_measures", arguments).await.unwrap();
    let after = read(&server, 1).await;
    assert_eq!(after[1]["beats"], riff(), "the mark became notes");
    assert_eq!(
        (&after[2]["measure"], &after[2]["voice"]),
        (&json!(2), &json!(2))
    );
}

#[tokio::test]
async fn marks_and_expands_repeated_measures() {
    let mut song = test_songs::tempo_changes();
    let first = song.tracks[0].measures[1].clone();
    for bar in [0, 2, 3] {
        song.tracks[0].measures[bar] = first.clone();
    }
    let server = open_gp(&song).await;
    let before = read(&server, 1).await;
    let marked = call(&server, "apply_simile_marks", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(marked["changed"], json!([2, 3, 4]));
    assert_eq!(
        read(&server, 1).await[3],
        json!({"measure": 4, "simile_mark": "Simple"})
    );
    let expanded = call(
        &server,
        "apply_simile_marks",
        json!({"track": 1, "expand": true, "from": 3}),
    );
    assert_eq!(expanded.await.unwrap()["changed"], json!([3, 4]));
    let arguments = json!({"track": 1, "expand": true});
    call(&server, "apply_simile_marks", arguments)
        .await
        .unwrap();
    assert_eq!(read(&server, 1).await, before);
}

#[tokio::test]
async fn marks_pairs_and_mentions_groups_of_four() {
    let mut song = test_songs::simile_marks();
    let bars = [1, 2, 1, 2, 5, 6, 7, 8, 5, 6, 7, 8].map(|seed| {
        let mut measure = song.tracks[0].measures[0].clone();
        measure.voices[0].beats = test_songs::melody(seed);
        measure
    });
    song.measure_headers = vec![test_songs::header(4, 4); 12];
    song.tracks[0].measures = bars.to_vec();
    let song = test_songs::song("Pairs", song.measure_headers, song.tracks);
    let server = open_gp(&song).await;
    let marked = call(&server, "apply_simile_marks", json!({"track": 1}))
        .await
        .unwrap();
    assert_eq!(marked["changed"], json!([3, 4]));
    assert!(marked["notes"].to_string().contains("9"), "{marked}");
    let after = read(&server, 1).await;
    assert_eq!(after[2]["simile_mark"], "FirstOfDouble");
    assert_eq!(after[3]["simile_mark"], "SecondOfDouble");
    let expanded = call(
        &server,
        "apply_simile_marks",
        json!({"track": 1, "expand": true, "from": 4}),
    );
    assert_eq!(
        expanded.await.unwrap()["changed"],
        json!([3, 4]),
        "both halves"
    );
}

#[tokio::test]
async fn adds_fingering() {
    let mut song = test_songs::chords();
    let finger = guitarpro::Fingering::Little;
    song.tracks[0].measures[0].voices[0].beats[0].notes[1]
        .effect
        .left_hand_finger = finger;
    let server = open(&song).await;
    let fingers = async |server: &TestServer| -> Vec<Value> {
        let read = read(server, 1).await;
        let beats = read
            .iter()
            .flat_map(|entry| entry["beats"].as_array().unwrap().clone());
        let notes = beats.flat_map(|beat| beat["notes"].as_array().unwrap().clone());
        notes
            .filter(|note| note["fret"] != 0)
            .map(|note| note["left_finger"].clone())
            .collect()
    };
    let arguments = json!({"track": 1, "from": 1, "to": 1});
    let added = call(&server, "add_fingering", arguments).await.unwrap();
    // Am has three fretted notes, twice in the measure, and one has a finger.
    assert_eq!(added["changed_notes"], 5);
    let after = fingers(&server).await;
    assert_eq!(after.iter().filter(|finger| *finger == "little").count(), 1);
    assert!(after[..6].iter().all(Value::is_string) && after[6..].iter().all(Value::is_null));
    let arguments = json!({"track": 1, "replace": true});
    call(&server, "add_fingering", arguments).await.unwrap();
    let after = fingers(&server).await;
    assert!(after.iter().all(Value::is_string));
    assert!(after[..6].iter().all(|finger| finger != "little"));
    let server = open(&test_songs::band()).await;
    let error = call(&server, "add_fingering", json!({"track": 3}))
        .await
        .unwrap_err();
    assert!(error.contains("fretted instrument"), "{error}");
}
