//
//   saving.rs
//   tools::saving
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

//! `save_song`.

use std::io::{Cursor, Read};

use guitarpro::Song;
use guitarpro::model::legacy::effects::TrillEffect;
use guitarpro::model::legacy::key_signature::Duration;
use serde_json::{Value, json};

use super::{TestServer, test_songs};

async fn open(server: &TestServer, name: &str, bytes: &[u8]) {
    server.write(name, bytes);
    server
        .call("open_song", json!({"path": name}))
        .await
        .unwrap();
}

async fn save(server: &TestServer, arguments: Value) -> Result<Value, String> {
    let mut arguments = arguments;
    arguments["song"] = json!("song-1");
    server.call("save_song", arguments).await
}

fn read(server: &TestServer, name: &str) -> Vec<u8> {
    std::fs::read(server.workspace.path().join(name)).unwrap()
}

fn gp5(song: &Song) -> Vec<u8> {
    song.write((5, 1, 0), None).unwrap()
}

#[tokio::test]
async fn converts_and_keeps_the_source() {
    let server = TestServer::start().await;
    let source = test_songs::band().write_gp().unwrap();
    open(&server, "song.gp", &source).await;
    let saved = save(&server, json!({"path": "song.gp5"})).await.unwrap();
    assert_eq!(
        (&saved["path"], &saved["format"]),
        (&json!("song.gp5"), &json!("Guitar Pro 5.10"))
    );
    assert_eq!(saved["bytes"], read(&server, "song.gp5").len());
    assert_eq!(read(&server, "song.gp"), source);
    let list = server.call("list_songs", json!({})).await.unwrap();
    assert_eq!(list["open"][0]["source"], "song.gp");
}

#[tokio::test]
async fn says_when_nothing_is_lost() {
    let server = TestServer::start().await;
    open(&server, "song.gp5", &gp5(&test_songs::band())).await;
    let saved = save(&server, json!({"overwrite": true})).await.unwrap();
    assert_eq!(saved["nothing_lost"], true);
    assert!(saved.get("lost").is_none());
}

#[tokio::test]
async fn keeps_the_exact_version_unless_asked() {
    let server = TestServer::start().await;
    open(
        &server,
        "old.gp5",
        &test_songs::band().write((5, 0, 0), None).unwrap(),
    )
    .await;
    let saved = save(&server, json!({"overwrite": true})).await.unwrap();
    assert_eq!(saved["format"], "Guitar Pro 5.00");
    let saved = save(&server, json!({"path": "new.gp5", "version": "5.10"}))
        .await
        .unwrap();
    assert_eq!(saved["format"], "Guitar Pro 5.10");
    let saved = save(&server, json!({"path": "a.gp4"})).await.unwrap();
    assert_eq!(saved["format"], "Guitar Pro 4.06");
    for (path, version) in [("b.gp4", "5.00"), ("b.gp", "7"), ("b.gp5", "5.20")] {
        let error = save(&server, json!({"path": path, "version": version}))
            .await
            .unwrap_err();
        assert!(error.contains(version), "{error}");
    }
}

#[tokio::test]
async fn first_save_of_a_new_song_makes_the_source() {
    let server = TestServer::start().await;
    server
        .call("create_song", json!({"title": "New"}))
        .await
        .unwrap();
    let error = save(&server, json!({})).await.unwrap_err();
    assert!(error.contains("path"), "{error}");
    for path in ["song.pdf", "song"] {
        let error = save(&server, json!({"path": path})).await.unwrap_err();
        assert!(
            error.contains(".gp5") && error.contains(".musicxml"),
            "{error}"
        );
    }
    let saved = save(&server, json!({"path": "new.gp"})).await.unwrap();
    assert_eq!(saved["unsaved_changes"], false);
    let list = server.call("list_songs", json!({})).await.unwrap();
    assert_eq!(list["open"][0]["source"], "new.gp");
    assert_eq!(list["open"][0]["unsaved_changes"], false);
    let error = save(&server, json!({})).await.unwrap_err();
    assert!(
        error.contains("new.gp already exists") && error.contains("overwrite"),
        "{error}"
    );
    save(&server, json!({"overwrite": true})).await.unwrap();
}

#[tokio::test]
async fn protects_existing_files() {
    let server = TestServer::start().await;
    open(&server, "song.gp5", &gp5(&test_songs::band())).await;
    server.write("other.gp5", b"precious");
    let error = save(&server, json!({"path": "other.gp5"}))
        .await
        .unwrap_err();
    assert!(
        error.contains("other.gp5") && error.contains("overwrite"),
        "{error}"
    );
    assert_eq!(read(&server, "other.gp5"), b"precious");
    let changed = gp5(&test_songs::tempo_changes());
    server.write("song.gp5", &changed);
    let error = save(&server, json!({"overwrite": true})).await.unwrap_err();
    assert!(
        error.contains("another program") && error.contains("another path"),
        "{error}"
    );
    assert_eq!(read(&server, "song.gp5"), changed);
    let error = save(&server, json!({"path": "missing/song.gp5"}))
        .await
        .unwrap_err();
    assert!(error.contains("missing"), "{error}");
}

#[tokio::test]
async fn refuses_to_replace_a_file_with_losses() {
    let server = TestServer::start().await;
    let source = test_songs::with_backing_track();
    open(&server, "song.gp", &source).await;
    let error = save(&server, json!({"overwrite": true})).await.unwrap_err();
    for part in ["track.mp3", "sync_points", "accept_losses"] {
        assert!(error.contains(part), "{error}");
    }
    assert_eq!(read(&server, "song.gp"), source);
    let saved = save(&server, json!({"overwrite": true, "accept_losses": true}))
        .await
        .unwrap();
    assert_eq!(saved["nothing_lost"], false);
    assert_eq!(saved["lost"].as_array().unwrap().len(), 2);
    let saved = save(&server, json!({"overwrite": true})).await.unwrap();
    assert_eq!(
        saved["nothing_lost"], true,
        "the file has no backing track any more"
    );
}

#[tokio::test]
async fn keeps_embedded_settings() {
    let server = TestServer::start().await;
    open(&server, "song.gp", &test_songs::with_backing_track()).await;
    save(&server, json!({"path": "copy.gp"})).await.unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(read(&server, "copy.gp"))).unwrap();
    for (name, expected) in [
        ("Content/BinaryStylesheet", "style"),
        ("Content/PartConfiguration", "parts"),
        ("VERSION", "7.0"),
    ] {
        let mut content = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, expected);
    }
}

#[tokio::test]
async fn reports_losses_of_a_new_file_without_refusing() {
    let server = TestServer::start().await;
    open(&server, "song.gp5", &gp5(&test_songs::beat_attributes().0)).await;
    let saved = save(&server, json!({"path": "song.gp"})).await.unwrap();
    let lost = saved["lost"].as_array().unwrap();
    let volume = lost
        .iter()
        .find(|loss| loss["what"] == "beats.change.volume")
        .unwrap();
    assert_eq!(volume["count"], 1);
    assert!(
        volume["places"][0]
            .as_str()
            .unwrap()
            .starts_with("track 1, measure")
    );
}

#[tokio::test]
async fn converts_trills_of_gp_files() {
    let server = TestServer::start().await;
    let mut song = test_songs::band();
    song.tracks[0].measures[2].voices[0].beats[0].notes[0]
        .effect
        .trill = Some(TrillEffect {
        fret: 3,
        duration: Duration::default(),
    });
    open(&server, "song.gp", &song.write_gp().unwrap()).await;
    for path in ["a.gp3", "a.gp4", "a.gp5"] {
        save(&server, json!({"path": path})).await.unwrap();
    }
}

#[tokio::test]
async fn an_unwritable_song_changes_no_file() {
    let server = TestServer::start().await;
    let guitar = json!({"name": "Guitar", "tuning": "guitar 8-string"});
    server
        .call("create_song", json!({"tracks": [guitar]}))
        .await
        .unwrap();
    server.write("old.gp5", b"precious");
    let arguments = json!({"path": "old.gp5", "overwrite": true, "accept_losses": true});
    let error = save(&server, arguments).await.unwrap_err();
    assert!(error.contains("track 1"), "{error}");
    assert_eq!(read(&server, "old.gp5"), b"precious");
    assert_eq!(
        std::fs::read_dir(server.workspace.path()).unwrap().count(),
        1
    );
}
