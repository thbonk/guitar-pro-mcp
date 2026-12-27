//
//   tracks.rs
//   tools::tracks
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

//! `update_song` and the tools for tracks.

use std::sync::Arc;

use guitarpro::Song;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use super::{TestServer, test_songs};

pub(super) async fn open(song: &Song) -> TestServer {
    let server = TestServer::start().await;
    server.write("song.gp5", &song.write((5, 1, 0), None).unwrap());
    server
        .call("open_song", json!({"path": "song.gp5"}))
        .await
        .unwrap();
    server
}

pub(super) async fn call(
    server: &TestServer,
    tool: &'static str,
    arguments: Value,
) -> Result<Value, String> {
    let mut arguments = arguments;
    arguments["song"] = json!("song-1");
    server.call(tool, arguments).await
}

pub(super) async fn overview(server: &TestServer) -> Value {
    call(server, "read_song", json!({})).await.unwrap()
}

pub(super) async fn section(server: &TestServer, name: &str) -> Value {
    let mut result = call(server, "read_song", json!({"sections": [name]}))
        .await
        .unwrap();
    result[name].take()
}

/// String and fret of the first note of a track.
async fn first_note(server: &TestServer, track: usize) -> Value {
    let read = call(server, "read_measures", json!({"track": track, "count": 1}))
        .await
        .unwrap();
    read["measures"][0]["beats"][0]["notes"][0].clone()
}

#[tokio::test]
async fn updates_only_given_properties() {
    let mut song = test_songs::band();
    song.album = "Live".to_owned();
    let server = open(&song).await;
    let arguments = json!({
        "title": "New", "artist": "", "transcriber": "Ada", "instructions": "slowly", "notices": ["a", "b"],
        "tempo": 90, "tempo_name": "Adagio", "show_tempo": false,
    });
    call(&server, "update_song", arguments).await.unwrap();
    let song = overview(&server).await;
    assert_eq!(
        (&song["title"], &song["artist"], &song["album"]),
        (&json!("New"), &json!(""), &json!("Live"))
    );
    assert_eq!(
        (&song["transcriber"], &song["instructions"]),
        (&json!("Ada"), &json!("slowly"))
    );
    assert_eq!(
        (&song["tempo"], &song["tempo_name"], &song["tempo_hidden"]),
        (&json!(90), &json!("Adagio"), &json!(true))
    );
    assert_eq!(song["notices"], json!(["a", "b"]));
    assert_eq!(song["unsaved_changes"], true);
    call(&server, "save_song", json!({"path": "new.gp"}))
        .await
        .unwrap();
    let saved = server
        .call("open_song", json!({"path": "new.gp"}))
        .await
        .unwrap();
    let saved = server
        .call("read_song", json!({"song": saved["song"]}))
        .await
        .unwrap();
    assert_eq!(
        (&saved["transcriber"], &saved["instructions"]),
        (&json!("Ada"), &json!("slowly"))
    );
    for tempo in [0, 1000] {
        let error = call(
            &server,
            "update_song",
            json!({"title": "X", "tempo": tempo}),
        )
        .await
        .unwrap_err();
        assert!(error.contains("1 to 999"), "{error}");
    }
    assert_eq!(
        overview(&server).await["title"],
        "New",
        "a refused edit changes nothing"
    );
}

#[tokio::test]
async fn updates_the_page_setup() {
    let server = open(&test_songs::band()).await;
    let page = json!({"width": 200, "margin_top": 5, "scale": 0.5, "texts": [
        {"element": "title", "text": "* %title% *"}, {"element": "album", "shown": false}
    ]});
    call(&server, "update_song", json!({"page_setup": page}))
        .await
        .unwrap();
    let page = section(&server, "page_setup").await;
    assert_eq!(
        (
            &page["width"],
            &page["height"],
            &page["margin_top"],
            &page["scale"]
        ),
        (&json!(200), &json!(297), &json!(5), &json!(0.5))
    );
    let texts = page["texts"].as_array().unwrap();
    assert_eq!(texts.len(), 8);
    assert_eq!(texts[0], json!({"element": "title", "text": "* %title% *"}));
    for page in [
        json!({"width": 0}),
        json!({"scale": 0}),
        json!({"scale": -1}),
    ] {
        assert!(
            call(&server, "update_song", json!({"page_setup": page}))
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn adds_tracks() {
    let server = open(&test_songs::band()).await;
    let bass = json!({"name": "Fretless", "instrument": "Fretless Bass"});
    let added = call(&server, "add_track", json!({"track": bass, "position": 2}))
        .await
        .unwrap();
    assert_eq!(
        (&added["track"], &added["tuning"]),
        (&json!(2), &json!(["G2", "D2", "A1", "E1"]))
    );
    let drums = json!({"name": "Shaker", "instrument": "percussion"});
    let added = call(&server, "add_track", json!({"track": drums}))
        .await
        .unwrap();
    assert_eq!(added["track"], 5);
    let song = overview(&server).await;
    let names: Vec<_> = song["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|track| track["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Guitar", "Fretless", "Bass", "Drums", "Shaker"]);
    let error = call(
        &server,
        "add_track",
        json!({"track": {"name": "x"}, "position": 9}),
    )
    .await
    .unwrap_err();
    assert!(error.contains("1 to 6"), "{error}");
}

#[tokio::test]
async fn updates_a_track() {
    let server = open(&test_songs::band()).await;
    let arguments = json!({
        "track": 1, "name": "Lead", "short_name": "Ld.", "instrument": "Distortion Guitar", "color": "#0000ff",
        "volume": 80, "pan": 32, "chorus": 8, "mute": true, "solo": false, "tablature": true, "banjo": true,
    });
    let changed = call(&server, "update_track", arguments).await.unwrap();
    assert_eq!(
        (&changed["name"], &changed["instrument"]),
        (&json!("Lead"), &json!("Distortion Guitar"))
    );
    let mixer = section(&server, "mixer").await;
    assert_eq!(
        (&mixer[0]["volume"], &mixer[0]["pan"], &mixer[0]["chorus"]),
        (&json!(80), &json!(32), &json!(8))
    );
    assert_eq!(
        (&mixer[0]["mute"], &mixer[1]["volume"]),
        (&json!(true), &json!(104))
    );
    let notation = section(&server, "notation").await;
    assert_eq!(
        (&notation[0]["color"], &notation[0]["short_name"]),
        (&json!("#0000ff"), &json!("Ld."))
    );
    assert_eq!(
        (&notation[0]["tablature"], &notation[0]["banjo"]),
        (&json!(true), &json!(true))
    );
    for (arguments, expected) in [
        (json!({"track": 1, "volume": 128}), "0 to 127"),
        (
            json!({"track": 1, "instrument": "percussion"}),
            "percussion",
        ),
        (json!({"track": 3, "instrument": "Violin"}), "percussion"),
        (json!({"track": 4, "name": "x"}), "tracks 1 to 3"),
    ] {
        let error = call(&server, "update_track", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn a_track_with_a_shared_channel_gets_its_own() {
    let mut song = test_songs::band();
    song.tracks[1].channel_index = song.tracks[0].channel_index;
    let server = open(&song).await;
    call(&server, "update_track", json!({"track": 2, "volume": 40}))
        .await
        .unwrap();
    let mixer = section(&server, "mixer").await;
    assert_eq!(
        (&mixer[0]["volume"], &mixer[1]["volume"]),
        (&json!(104), &json!(40))
    );
}

#[tokio::test]
async fn changes_the_tuning() {
    let server = open(&test_songs::band()).await;
    let changed = call(
        &server,
        "update_track",
        json!({"track": 1, "tuning": "guitar drop D", "capo": 1}),
    )
    .await
    .unwrap();
    assert_eq!(changed["tuning"][5], "D2");
    let notes = changed["notes"].to_string();
    assert!(
        notes.contains("string 6") && notes.contains("2 semitones lower"),
        "{notes}"
    );
    assert!(
        notes.contains("capo") && notes.contains("1 semitone higher"),
        "{notes}"
    );
    assert_eq!(
        first_note(&server, 1).await,
        json!({"string": 1, "fret": 0})
    );
    let error = call(
        &server,
        "update_track",
        json!({"track": 1, "tuning": ["E4", "B3"]}),
    )
    .await
    .unwrap_err();
    assert!(
        error.contains("string 6") && error.contains("measure 1"),
        "{error}"
    );
    let error = call(&server, "update_track", json!({"track": 1, "frets": 8}))
        .await
        .unwrap_err();
    assert!(
        error.contains("fret 9") && error.contains("measure 8"),
        "{error}"
    );
    let error = call(
        &server,
        "update_track",
        json!({"track": 3, "tuning": "ukulele"}),
    )
    .await
    .unwrap_err();
    assert!(error.contains("percussion"), "{error}");
}

#[tokio::test]
async fn removes_tracks() {
    let mut song = test_songs::band();
    song.lyrics.track_choice = 1;
    song.lyrics.lines = vec![(0, 1, "la la".to_owned())];
    let beat = &mut song.tracks[0].measures[1].voices[0].beats[1];
    beat.effect.mix_table_change = test_songs::tempo_change(90);
    let server = open(&song).await;
    let removed = call(&server, "remove_tracks", json!({"tracks": [1]}))
        .await
        .unwrap();
    assert_eq!(
        removed["tracks"],
        json!([{"track": 1, "was": 2, "name": "Bass"}, {"track": 2, "was": 3, "name": "Drums"}])
    );
    let notes = removed["notes"].to_string();
    assert!(
        notes.contains("lyrics") && notes.contains("tempo"),
        "{notes}"
    );
    let read = call(
        &server,
        "read_measures",
        json!({"track": 1, "from": 2, "count": 1}),
    )
    .await
    .unwrap();
    assert!(read.to_string().contains(r#""tempo":90"#), "{read}");
    let error = call(&server, "remove_tracks", json!({"tracks": [1, 2]}))
        .await
        .unwrap_err();
    assert!(error.contains("at least one"), "{error}");
    assert_eq!(
        overview(&server).await["tracks"].as_array().unwrap().len(),
        2
    );
}

#[tokio::test]
async fn reorders_tracks() {
    let server = open(&test_songs::band()).await;
    let error = call(&server, "reorder_tracks", json!({"order": [3, 1]}))
        .await
        .unwrap_err();
    assert!(error.contains("track 2 is missing"), "{error}");
    let error = call(&server, "reorder_tracks", json!({"order": [3, 1, 1, 2]}))
        .await
        .unwrap_err();
    assert!(error.contains("track 1 is named twice"), "{error}");
    let moved = call(&server, "reorder_tracks", json!({"order": [3, 1, 2]}))
        .await
        .unwrap();
    assert_eq!(
        moved["tracks"][0],
        json!({"track": 1, "was": 3, "name": "Drums"})
    );
    assert_eq!(
        first_note(&server, 2).await,
        json!({"string": 1, "fret": 0})
    );
}

/// Two guitars; the second plays from measure 3 on, the first up to measure 4.
fn two_guitars() -> Song {
    let bar = |plays: bool, seed: i16| {
        if plays {
            test_songs::melody(seed)
        } else {
            vec![test_songs::rest(1)]
        }
    };
    let tracks = [("Rhythm", 1..5), ("Solo", 3..7)].map(|(name, range)| {
        let bars = (1..7)
            .map(|bar_number| bar(range.contains(&bar_number), bar_number))
            .collect();
        test_songs::track(name, &test_songs::GUITAR, 25, bars)
    });
    test_songs::song("Duo", vec![test_songs::header(4, 4); 6], tracks.into())
}

#[tokio::test]
async fn previews_a_merge() {
    let server = open(&two_guitars()).await;
    let preview = call(
        &server,
        "merge_tracks",
        json!({"first": 1, "second": 2, "preview": true}),
    )
    .await
    .unwrap();
    assert_eq!(
        preview["both_play"],
        json!([{"measure": 3, "both_fit": true}, {"measure": 4, "both_fit": true}])
    );
    assert_eq!(preview["unreachable_notes"], 0);
    let song = overview(&server).await;
    assert_eq!(song["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(song["unsaved_changes"], false);
}

#[tokio::test]
async fn merges_tracks() {
    let server = open(&two_guitars()).await;
    let arguments = json!({"first": 1, "second": 2, "choices": [{"from": 3, "take": "both"}]});
    let merged = call(&server, "merge_tracks", arguments).await.unwrap();
    assert_eq!(
        (&merged["track"], &merged["dropped_notes"]),
        (&json!(3), &json!(0))
    );
    let song = overview(&server).await;
    assert_eq!(song["tracks"][2]["name"], "Rhythm + Solo");
    assert_eq!(song["tracks"].as_array().unwrap().len(), 3);
    let read = async |track: usize| {
        let read = call(&server, "read_measures", json!({"track": track}))
            .await
            .unwrap();
        read["measures"].as_array().unwrap().clone()
    };
    let (rhythm, solo, both) = (read(1).await, read(2).await, read(3).await);
    let voices = |measure: usize| -> Vec<Value> {
        both.iter()
            .filter(|entry| entry["measure"] == measure)
            .map(|entry| entry["beats"].clone())
            .collect()
    };
    assert_eq!(voices(1), [rhythm[0]["beats"].clone()]);
    assert_eq!(
        voices(3),
        [rhythm[2]["beats"].clone(), solo[2]["beats"].clone()]
    );
    assert_eq!(
        voices(4),
        [rhythm[3]["beats"].clone()],
        "without a choice, the first track wins"
    );
    assert_eq!(voices(5), [solo[4]["beats"].clone()]);
}

#[tokio::test]
async fn refuses_impossible_merges() {
    let server = open(&test_songs::band()).await;
    for (arguments, expected) in [
        (json!({"first": 1, "second": 3}), "percussion"),
        (json!({"first": 1, "second": 1}), "two different tracks"),
        (json!({"first": 1, "second": 9}), "tracks 1 to 3"),
        (
            json!({"first": 1, "second": 2, "choices": [{"from": 5, "to": 4, "take": "both"}]}),
            "measure 5",
        ),
    ] {
        let error = call(&server, "merge_tracks", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(
        overview(&server).await["tracks"].as_array().unwrap().len(),
        3
    );
}

#[tokio::test]
async fn applies_simultaneous_edits() {
    let server = Arc::new(TestServer::start().await);
    server
        .call("create_song", json!({"measures": 4}))
        .await
        .unwrap();
    let mut edits = JoinSet::new();
    for number in 0..20 {
        let server = Arc::clone(&server);
        edits.spawn(async move {
            let track = json!({"name": format!("Track {number}")});
            call(&server, "add_track", json!({"track": track}))
                .await
                .unwrap();
        });
    }
    edits.join_all().await;
    assert_eq!(
        overview(&server).await["tracks"].as_array().unwrap().len(),
        21
    );
}
