//
//   reading.rs
//   tools::reading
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

//! `read_song` and `read_measures`.

use guitarpro::Song;
use serde_json::{Value, json};

use super::{TestServer, test_songs};

/// Opens a song of the test songs as `song-1`.
async fn open(server: &TestServer, song: &Song) {
    server.write("song.gp5", &song.write((5, 1, 0), None).unwrap());
    server
        .call("open_song", json!({"path": "song.gp5"}))
        .await
        .unwrap();
}

async fn section(server: &TestServer, name: &str) -> Value {
    let arguments = json!({"song": "song-1", "sections": [name]});
    let mut result = server.call("read_song", arguments).await.unwrap();
    assert_eq!(result["song"], "song-1");
    assert!(
        result.get("tracks").is_none(),
        "sections replace the overview"
    );
    result[name].take()
}

#[tokio::test]
async fn reads_a_range_of_measures() {
    let server = TestServer::start().await;
    open(&server, &test_songs::band()).await;
    let arguments = json!({"song": "song-1", "track": 1, "from": 3, "count": 2});
    let result = server.call("read_measures", arguments).await.unwrap();
    assert_eq!(result["track"], 1);
    assert!(result.get("end_of_song").is_none());
    let measures = result["measures"].as_array().unwrap();
    assert_eq!(measures.len(), 2);
    assert_eq!(
        measures[0],
        json!({"measure": 3, "voice": 1, "beats": [
            {"duration": 4, "notes": [{"string": 1, "fret": 2}, {"string": 6, "fret": 3}]},
            {"duration": 4, "notes": [{"string": 2, "fret": 3}, {"string": 6, "fret": 3}]},
            {"duration": 4, "notes": [{"string": 3, "fret": 4}, {"string": 6, "fret": 3}]},
            {"duration": 4, "notes": [{"string": 1, "fret": 5}, {"string": 6, "fret": 3}]},
        ]})
    );
}

#[tokio::test]
async fn says_where_the_song_ends() {
    let server = TestServer::start().await;
    open(&server, &test_songs::band()).await;
    let read = |from: usize| {
        server.call(
            "read_measures",
            json!({"song": "song-1", "track": 2, "from": from}),
        )
    };
    let result = read(5).await.unwrap();
    assert_eq!(result["measures"].as_array().unwrap().len(), 4);
    assert_eq!(result["end_of_song"], true);
    let error = read(9).await.unwrap_err();
    assert!(error.contains("measures 1 to 8 are valid"), "{error}");
}

#[tokio::test]
async fn refuses_wrong_ranges_and_tracks() {
    let server = TestServer::start().await;
    open(&server, &test_songs::band()).await;
    for (arguments, expected) in [
        (
            json!({"song": "song-1", "track": 9}),
            "track 9 does not exist; tracks 1 to 3 are valid",
        ),
        (
            json!({"song": "song-1", "track": 1, "count": 33}),
            "1 to 32",
        ),
        (json!({"song": "song-1", "track": 1, "count": 0}), "1 to 32"),
        (json!({"song": "song-7", "track": 1}), "song-7"),
        (json!({"track": 1}), "missing field `song`"),
    ] {
        let error = server.call("read_measures", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn shows_rests_and_simile_marks() {
    let server = TestServer::start().await;
    let song = test_songs::simile_marks();
    server.write("song.gp", &song.write_gp().unwrap());
    server
        .call("open_song", json!({"path": "song.gp"}))
        .await
        .unwrap();
    let result = server
        .call("read_measures", json!({"song": "song-1", "track": 1}))
        .await
        .unwrap();
    let measures = result["measures"].as_array().unwrap();
    assert_eq!(measures[1], json!({"measure": 2, "simile_mark": "Simple"}));
    assert_eq!(
        measures[5],
        json!({"measure": 6, "simile_mark": "FirstOfDouble"})
    );
    server
        .call("create_song", json!({"measures": 1}))
        .await
        .unwrap();
    let result = server
        .call("read_measures", json!({"song": "song-2", "track": 1}))
        .await
        .unwrap();
    assert_eq!(result["measures"], json!([{"measure": 1, "rest": true}]));
}

#[tokio::test]
async fn cuts_long_results_between_measures() {
    let server = TestServer::start().await;
    let bar = || -> Vec<_> {
        let notes: Vec<_> = (1..=6).map(|string| (string, 12)).collect();
        (0..32).map(|_| test_songs::frets(32, &notes)).collect()
    };
    let headers = vec![test_songs::header(4, 4); 20];
    let guitar = test_songs::track(
        "Guitar",
        &test_songs::GUITAR,
        25,
        (0..20).map(|_| bar()).collect(),
    );
    open(&server, &test_songs::song("Dense", headers, vec![guitar])).await;
    let mut from = 1;
    let mut seen = Vec::new();
    loop {
        let arguments = json!({"song": "song-1", "track": 1, "from": from, "count": 32});
        let result = server.call("read_measures", arguments).await.unwrap();
        let measures = result["measures"].as_array().unwrap();
        seen.extend(
            measures
                .iter()
                .map(|entry| entry["measure"].as_u64().unwrap()),
        );
        match result["incomplete_continue_from"].as_u64() {
            Some(next) => from = next,
            None => break,
        }
    }
    assert_eq!(seen, (1..=20).collect::<Vec<_>>());
}

#[tokio::test]
async fn shows_pitches_and_percussion() {
    let server = TestServer::start().await;
    let mut song = test_songs::band();
    song.tracks[0].offset = 2;
    open(&server, &song).await;
    let first_note = async |track: usize| {
        let arguments = json!({"song": "song-1", "track": track, "count": 1, "pitches": true});
        let result = server.call("read_measures", arguments).await.unwrap();
        result["measures"][0]["beats"][0]["notes"][0].clone()
    };
    assert_eq!(
        first_note(1).await,
        json!({"string": 1, "fret": 0, "pitch": "F#4"})
    );
    assert_eq!(
        first_note(3).await,
        json!({"percussion": 42, "name": "Closed Hi-Hat"})
    );
}

#[tokio::test]
async fn gives_an_overview_of_a_song() {
    let server = TestServer::start().await;
    let mut song = test_songs::repeats();
    song.album = "Live".to_owned();
    song.author = "Ada".to_owned();
    song.notice = vec!["One".to_owned(), "Two".to_owned()];
    open(&server, &song).await;
    let result = server
        .call("read_song", json!({"song": "song-1"}))
        .await
        .unwrap();
    assert_eq!(
        (&result["file"], &result["format"]),
        (&json!("song.gp5"), &json!("Guitar Pro 5.10"))
    );
    assert_eq!(
        (&result["title"], &result["album"], &result["music"]),
        (&json!("Repeats"), &json!("Live"), &json!("Ada"))
    );
    assert_eq!(result["notices"], json!(["One", "Two"]));
    assert!(result.get("words").is_none(), "empty texts are left out");
    assert_eq!(result["measures"], 8);
    assert_eq!(result["tracks"][0]["name"], "Guitar");
    let changes = result["measure_changes"].as_array().unwrap();
    assert_eq!(changes[0]["marker"], "Intro");
    assert_eq!(
        changes[1],
        json!({"measure": 2, "repeat_start": true, "triplet_feel": "none"})
    );
    assert_eq!(result["more_sections"], json!([]));
}

#[tokio::test]
async fn cuts_a_long_list_of_changes() {
    let server = TestServer::start().await;
    let headers: Vec<_> = (0..900)
        .map(|bar| test_songs::header(if bar % 2 == 0 { 3 } else { 4 }, 4))
        .collect();
    let beats = |bar: i8| (0..3 + bar % 2).map(|_| test_songs::rest(4)).collect();
    let bars = (0..900).map(|bar| beats((bar % 2) as i8)).collect();
    let guitar = test_songs::track("Guitar", &test_songs::GUITAR, 25, bars);
    open(&server, &test_songs::song("Long", headers, vec![guitar])).await;
    let result = server
        .call("read_song", json!({"song": "song-1"}))
        .await
        .unwrap();
    let last = result["measure_changes"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["measure"]
        .as_u64()
        .unwrap();
    let note = result["incomplete"][0].as_str().unwrap();
    assert!(
        note.contains(&format!("from_measure {}", last + 1)),
        "{note}"
    );
    let arguments = json!({"song": "song-1", "from_measure": last + 1});
    let result = server.call("read_song", arguments).await.unwrap();
    assert_eq!(result["measure_changes"][0]["measure"], last + 1);
    assert!(result.get("incomplete").is_none());
}

#[tokio::test]
async fn shows_mixer_and_notation() {
    let server = TestServer::start().await;
    let mut song = test_songs::band();
    song.tracks[1].mute = true;
    song.tracks[1].short_name = "Bs.".to_owned();
    song.tracks[1].color = 0x00ff00;
    song.tracks[1].settings.tablature = true;
    (song.channels[2].volume, song.channels[2].balance) = (96, 32);
    open(&server, &song).await;
    let mixer = section(&server, "mixer").await;
    assert_eq!(mixer.as_array().unwrap().len(), 3);
    assert_eq!(
        mixer[1],
        json!({"track": 2, "volume": 96, "pan": 32, "chorus": 0, "reverb": 0, "phaser": 0, "tremolo": 0, "mute": true})
    );
    let arguments = json!({"song": "song-1", "sections": ["notation"], "track": 2});
    let notation = server.call("read_song", arguments).await.unwrap()["notation"].take();
    assert_eq!(notation.as_array().unwrap().len(), 1);
    assert_eq!(notation[0]["track"], 2);
    assert_eq!(
        (&notation[0]["color"], &notation[0]["frets"]),
        (&json!("#00ff00"), &json!(24))
    );
    assert_eq!(notation[0]["tablature"], true);
}

#[tokio::test]
async fn shows_lyrics_and_chord_diagrams() {
    let server = TestServer::start().await;
    server.write("song.gp", &test_songs::lyrics().write_gp().unwrap());
    server
        .call("open_song", json!({"path": "song.gp"}))
        .await
        .unwrap();
    let overview = server
        .call("read_song", json!({"song": "song-1"}))
        .await
        .unwrap();
    assert_eq!(overview["more_sections"], json!(["lyrics"]));
    assert_eq!(
        section(&server, "lyrics").await,
        json!([{"track": 1, "line": 1, "from_measure": 2, "text": "Hel-lo world"}])
    );
    server.write(
        "chords.gp5",
        &test_songs::chords().write((5, 1, 0), None).unwrap(),
    );
    server
        .call("open_song", json!({"path": "chords.gp5"}))
        .await
        .unwrap();
    let overview = server
        .call("read_song", json!({"song": "song-2"}))
        .await
        .unwrap();
    assert_eq!(overview["more_sections"], json!(["chord_diagrams"]));
    let arguments = json!({"song": "song-2", "sections": ["chord_diagrams"]});
    let diagrams = server.call("read_song", arguments).await.unwrap()["chord_diagrams"].take();
    assert_eq!(diagrams.as_array().unwrap().len(), 4);
    assert_eq!(
        diagrams[0],
        json!({"track": 1, "chord": "Am", "first_fret": 1, "frets": [0, 1, 2, 2, 0, null]})
    );
}

#[tokio::test]
async fn shows_the_page_setup() {
    let server = TestServer::start().await;
    let mut song = test_songs::band();
    song.page_setup.page_size.x = 200;
    song.page_setup.header_and_footer = 0x101;
    open(&server, &song).await;
    let overview = server
        .call("read_song", json!({"song": "song-1"}))
        .await
        .unwrap();
    assert_eq!(overview["more_sections"], json!(["page_setup"]));
    let page = section(&server, "page_setup").await;
    assert_eq!(
        (&page["width"], &page["height"]),
        (&json!(200), &json!(297))
    );
    assert_eq!(
        page["texts"],
        json!([{"element": "title", "text": "%title%"}, {"element": "page_number", "text": "Page %N%/%P%"}])
    );
}

#[tokio::test]
async fn shows_embedded_files_and_sync_points() {
    let server = TestServer::start().await;
    server.write("song.gp", &test_songs::with_backing_track());
    server
        .call("open_song", json!({"path": "song.gp"}))
        .await
        .unwrap();
    let overview = server
        .call("read_song", json!({"song": "song-1"}))
        .await
        .unwrap();
    assert_eq!(
        overview["more_sections"],
        json!(["embedded_files", "sync_points"])
    );
    let files = section(&server, "embedded_files").await;
    assert!(
        files
            .as_array()
            .unwrap()
            .contains(&json!({"name": "Content/Assets/track.mp3", "kind": "audio", "bytes": 1000})),
        "{files}"
    );
    assert_eq!(
        section(&server, "sync_points").await,
        json!([{"measure": 1, "tempo": 120.0, "audio_frame": 0}, {"measure": 3, "pass": 2, "tempo": 118.5, "audio_frame": 44100}])
    );
}
