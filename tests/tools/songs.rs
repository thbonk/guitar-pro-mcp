//
//   songs.rs
//   tools::songs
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

//! `list_songs`, `open_song`, `create_song` and `close_song`.

use guitarpro::convert::optimized::legacy::legacy_song_to_loaded_score;
use serde_json::json;

use super::{TestServer, test_songs};

fn gp5() -> Vec<u8> {
    test_songs::band().write((5, 1, 0), None).unwrap()
}

#[tokio::test]
async fn opens_a_song_with_an_overview() {
    let server = TestServer::start().await;
    server.write("live/song.gp4", &gp5());
    let opened = server
        .call("open_song", json!({"path": "live/song.gp4"}))
        .await
        .unwrap();
    assert_eq!(opened["song"], "song-1");
    assert_eq!(
        opened["format"], "Guitar Pro 5.10",
        "the content decides, not the name"
    );
    assert_eq!(
        (&opened["title"], &opened["artist"]),
        (&json!("Band"), &json!("The Testers"))
    );
    assert_eq!(
        (&opened["tempo"], &opened["measures"]),
        (&json!(120), &json!(8))
    );
    assert_eq!(opened["time_signature"], "4/4");
    assert_eq!(opened["key"], "C major");
    assert_eq!(
        opened["tracks"],
        json!([
            {"track": 1, "name": "Guitar", "instrument": "Clean Guitar", "tuning": ["E4", "B3", "G3", "D3", "A2", "E2"]},
            {"track": 2, "name": "Bass", "instrument": "Fingered Bass", "tuning": ["G2", "D2", "A1", "E1"]},
            {"track": 3, "name": "Drums", "instrument": "percussion"},
        ])
    );
    assert!(opened.get("not_imported").is_none());
}

#[tokio::test]
async fn opens_every_format() {
    let server = TestServer::start().await;
    let song = test_songs::band();
    let score = legacy_song_to_loaded_score(&song).score;
    server.write("a.gp3", &song.write((3, 0, 0), None).unwrap());
    server.write("a.gp4", &song.write((4, 0, 6), None).unwrap());
    server.write("a.gp5", &gp5());
    server.write("a.gpx", &song.write_gpx().unwrap());
    server.write("a.gp", &song.write_gp().unwrap());
    server.write("a.json", &serde_json::to_vec(&score).unwrap());
    for (path, format) in [
        ("a.gp3", "Guitar Pro 3"),
        ("a.gp4", "Guitar Pro 4.06"),
        ("a.gp5", "Guitar Pro 5.10"),
        ("a.gpx", "Guitar Pro 6"),
        ("a.gp", "Guitar Pro 7 or later"),
        ("a.json", "score JSON"),
    ] {
        let opened = server
            .call("open_song", json!({"path": path}))
            .await
            .unwrap();
        assert_eq!(opened["format"], format);
        assert_eq!(
            (&opened["title"], &opened["measures"]),
            (&json!("Band"), &json!(8)),
            "{path}"
        );
    }
}

#[tokio::test]
async fn opening_an_open_file_gives_the_same_song() {
    let server = TestServer::start().await;
    server.write("a.gp5", &gp5());
    server.write("b.gp", &test_songs::band().write_gp().unwrap());
    server
        .call("open_song", json!({"path": "a.gp5"}))
        .await
        .unwrap();
    let again = server
        .call("open_song", json!({"path": "./a.gp5"}))
        .await
        .unwrap();
    assert_eq!(again["song"], "song-1");
    assert_eq!(again["already_open"], true);
    assert_eq!(again["unsaved_changes"], false);
    let other = server
        .call("open_song", json!({"path": "b.gp"}))
        .await
        .unwrap();
    assert_eq!(other["song"], "song-2");
    assert_eq!(other["format"], "Guitar Pro 7 or later");
}

#[tokio::test]
async fn explains_why_a_file_cannot_be_opened() {
    let server = TestServer::start().await;
    let mut clipboard = b"\x10CLIPBOARD GP 5.2".to_vec();
    clipboard.resize(100, 0);
    server.write("clip.gp5", &clipboard);
    server.write("cut.gp5", &gp5()[..900]);
    server.write(
        "crash.gpx",
        &[b"BCFZ".as_slice(), &2000i32.to_le_bytes(), &[0xff; 3]].concat(),
    );
    for (path, expected) in [
        ("clip.gp5", &["clip.gp5", "clipboard", ".musicxml"][..]),
        ("cut.gp5", &["cut.gp5", "damaged"]),
        ("crash.gpx", &["crash.gpx", "damaged"]),
        ("missing.gp5", &["missing.gp5 does not exist", "list_songs"]),
        ("../other.gp5", &["../other.gp5 is outside the workspace"]),
    ] {
        let error = server
            .call("open_song", json!({"path": path}))
            .await
            .unwrap_err();
        for part in expected {
            assert!(error.contains(part), "{path}: {error}");
        }
    }
    let list = server.call("list_songs", json!({})).await.unwrap();
    assert_eq!(list["open"], json!([]));
}

#[tokio::test]
async fn lists_files_and_open_songs() {
    let server = TestServer::start().await;
    server.write("a.gp5", &gp5());
    server.write("live/b.gp", b"12");
    server
        .call("open_song", json!({"path": "a.gp5"}))
        .await
        .unwrap();
    server
        .call("create_song", json!({"title": "New"}))
        .await
        .unwrap();
    let list = server.call("list_songs", json!({})).await.unwrap();
    assert_eq!(
        list,
        json!({
            "open": [
                {"song": "song-1", "title": "Band", "source": "a.gp5", "unsaved_changes": false},
                {"song": "song-2", "title": "New", "source": null, "unsaved_changes": true},
            ],
            "files": [
                {"path": "a.gp5", "format": "Guitar Pro 5", "bytes": gp5().len()},
                {"path": "live/b.gp", "format": "Guitar Pro 7 or later", "bytes": 2},
            ],
        })
    );
    let filtered = server
        .call("list_songs", json!({"folder": "live", "name": "B"}))
        .await
        .unwrap();
    assert_eq!(filtered["files"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn shows_at_most_200_files() {
    let server = TestServer::start().await;
    for number in 0..250 {
        server.write(&format!("{number:03}.gp5"), b"");
    }
    let list = server.call("list_songs", json!({})).await.unwrap();
    assert_eq!(list["files"].as_array().unwrap().len(), 200);
    assert_eq!(list["matching_files"], 250);
    let note = list["note"].as_str().unwrap();
    assert!(note.contains("folder") && note.contains("name"), "{note}");
}

#[tokio::test]
async fn creates_a_song_with_defaults() {
    let server = TestServer::start().await;
    let song = server.call("create_song", json!({})).await.unwrap();
    assert_eq!(song["song"], "song-1");
    assert_eq!(
        (&song["tempo"], &song["measures"]),
        (&json!(120), &json!(4))
    );
    assert_eq!(
        (&song["time_signature"], &song["key"]),
        (&json!("4/4"), &json!("C major"))
    );
    assert_eq!(song["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(
        song["tracks"][0]["tuning"],
        json!(["E4", "B3", "G3", "D3", "A2", "E2"])
    );
    assert_eq!(
        std::fs::read_dir(server.workspace.path()).unwrap().count(),
        0
    );
}

#[tokio::test]
async fn creates_a_song_as_described() {
    let server = TestServer::start().await;
    let song = server.call("create_song", json!({
        "title": "Blues", "artist": "Ada", "tempo": 88, "time_signature": "12/8", "key": "E minor", "measures": 12,
        "tracks": [
            {"name": "Lead", "instrument": "Overdrive Guitar", "tuning": "guitar drop D", "capo": 2},
            {"name": "Bass", "instrument": "33", "tuning": ["G2", "D2", "A1", "D1"], "color": "#00ff00"},
            {"name": "Drums", "instrument": "percussion"},
        ]
    })).await.unwrap();
    assert_eq!(
        (&song["title"], &song["artist"], &song["tempo"]),
        (&json!("Blues"), &json!("Ada"), &json!(88))
    );
    assert_eq!(
        (&song["time_signature"], &song["key"], &song["measures"]),
        (&json!("12/8"), &json!("E minor"), &json!(12))
    );
    assert_eq!(song["tracks"][0]["capo"], 2);
    assert_eq!(song["tracks"][0]["tuning"][5], "D2");
    assert_eq!(song["tracks"][1]["tuning"], json!(["G2", "D2", "A1", "D1"]));
    assert_eq!(song["tracks"][2]["instrument"], "percussion");
}

#[tokio::test]
async fn names_wrong_parameters() {
    let server = TestServer::start().await;
    for (arguments, expected) in [
        (json!({"tempo": 0}), "1 to 999"),
        (json!({"titel": "x"}), "unknown field `titel`"),
        (
            json!({"tracks": [{"name": "a"}, {"name": "b", "capo": "two"}]}),
            "tracks[1].capo",
        ),
        (
            json!({"tracks": [{"name": "a", "tuning": "sitar"}]}),
            "guitar drop D",
        ),
        (
            json!({"tracks": [{"name": "a", "color": "red"}]}),
            "#ff0000",
        ),
        (json!({"measures": 0}), "1 to 2000"),
    ] {
        let error = server.call("create_song", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[tokio::test]
async fn closes_songs() {
    let server = TestServer::start().await;
    server.call("create_song", json!({})).await.unwrap();
    let error = server
        .call("close_song", json!({"song": "song-1"}))
        .await
        .unwrap_err();
    assert!(
        error.contains("save_song") && error.contains("discard"),
        "{error}"
    );
    server
        .call("close_song", json!({"song": "song-1", "discard": true}))
        .await
        .unwrap();
    let error = server
        .call("close_song", json!({"song": "song-1"}))
        .await
        .unwrap_err();
    assert!(error.contains("list_songs"), "{error}");
}

#[tokio::test]
async fn refuses_a_17th_song() {
    let server = TestServer::start().await;
    for _ in 0..16 {
        server.call("create_song", json!({})).await.unwrap();
    }
    let error = server.call("create_song", json!({})).await.unwrap_err();
    assert!(
        error.contains("song-16") && error.contains("close_song"),
        "{error}"
    );
}
