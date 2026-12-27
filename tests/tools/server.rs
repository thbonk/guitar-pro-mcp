//
//   server.rs
//   tools::server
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

//! Checks of the complete server.

use serde_json::{Value, json};

use super::measures::to_gp;
use super::tracks::{call, open, overview};
use super::{TestServer, test_songs};

/// All tools and whether they are read-only or destructive.
const TOOLS: [(&str, bool, bool); 31] = [
    ("add_fingering", false, false),
    ("add_track", false, false),
    ("analyze_harmony", true, false),
    ("analyze_playability", true, false),
    ("analyze_structure", true, false),
    ("apply_simile_marks", false, false),
    ("close_song", false, true),
    ("compare_songs", true, false),
    ("copy_lyrics", false, false),
    ("create_song", false, false),
    ("export_midi", false, true),
    ("extract_attachment", false, true),
    ("find_positions", true, false),
    ("insert_measures", false, false),
    ("list_songs", true, false),
    ("merge_tracks", false, false),
    ("open_song", true, false),
    ("read_measures", true, false),
    ("read_song", true, false),
    ("remove_measures", false, false),
    ("remove_tracks", false, false),
    ("reorder_tracks", false, false),
    ("save_song", false, true),
    ("set_chords", false, false),
    ("set_lyrics", false, false),
    ("update_file_metadata", false, true),
    ("update_measures", false, false),
    ("update_song", false, false),
    ("update_track", false, false),
    ("write_layout", false, true),
    ("write_measures", false, false),
];

/// The names of properties without a description, in the schema of a tool.
fn undescribed(schema: &Value) -> Vec<String> {
    let properties = schema["properties"].as_object();
    let missing = properties.into_iter().flatten().filter(|(_, property)| {
        // A reference can carry the description of its type.
        let target = property["$ref"].as_str().unwrap_or_default();
        let name = target.rsplit('/').next().unwrap_or_default();
        property["description"].is_null() && schema["$defs"][name]["description"].is_null()
    });
    missing.map(|(name, _)| name.clone()).collect()
}

#[tokio::test]
async fn lists_self_describing_tools() {
    let server = TestServer::start().await;
    let list = server.client.list_tools(None).await.unwrap();
    let size = serde_json::to_string(&list).unwrap().len();
    assert!(size <= 50_000, "{size} bytes");
    let mut found = Vec::new();
    for tool in &list.tools {
        assert!(tool.description.is_some(), "{}", tool.name);
        let hints = tool.annotations.as_ref().unwrap();
        assert!(hints.title.is_some(), "{}", tool.name);
        let marks = [hints.read_only_hint, hints.destructive_hint].map(|hint| hint == Some(true));
        found.push((tool.name.as_ref(), marks[0], marks[1]));
        let schema = Value::Object(tool.input_schema.as_ref().clone());
        assert_eq!(undescribed(&schema), [""; 0], "{}", tool.name);
    }
    found.sort_unstable();
    assert_eq!(found, TOOLS);
}

/// The beats of a measure without what a format may add.
async fn beats(server: &TestServer, song: &Value, track: usize) -> Value {
    let arguments = json!({"song": song, "track": track, "count": 32});
    let mut read = server.call("read_measures", arguments).await.unwrap();
    read["measures"].take()
}

#[tokio::test]
async fn builds_a_song_and_saves_it_in_every_guitar_pro_format() {
    let server = TestServer::start().await;
    let tracks = json!([
        {"name": "Guitar", "instrument": "Clean Guitar"},
        {"name": "Bass", "instrument": "Fingered Bass"},
        {"name": "Drums", "instrument": "percussion"},
    ]);
    let arguments = json!({"title": "New", "tempo": 100, "measures": 2, "tracks": tracks});
    let song = server.call("create_song", arguments).await.unwrap()["song"].clone();
    let note = |string: i8, fret: i8| json!({"string": string, "fret": fret});
    let quarters = |notes: Value| vec![json!({"duration": 4, "notes": notes}); 4];
    let parts = [
        quarters(json!([note(1, 3), note(2, 5)])),
        quarters(json!([note(4, 3)])),
        quarters(json!([{"percussion": 36}, {"percussion": 42}])),
    ];
    let mut written = Vec::new();
    for (track, beats_of_part) in (1..).zip(&parts) {
        let measures = json!([
            {"measure": 1, "beats": beats_of_part}, {"measure": 2, "beats": beats_of_part},
        ]);
        let arguments = json!({"song": song, "track": track, "measures": measures});
        server.call("write_measures", arguments).await.unwrap();
        written.push(beats(&server, &song, track).await);
    }
    for extension in ["gp3", "gp4", "gp5", "gpx", "gp"] {
        let path = format!("new.{extension}");
        let saved = server
            .call("save_song", json!({"song": song, "path": path}))
            .await;
        let saved = saved.unwrap();
        assert_eq!(saved["nothing_lost"], true, "{saved}");
        let copy = format!("copy.{extension}");
        let bytes = std::fs::read(server.workspace.path().join(&path)).unwrap();
        server.write(&copy, &bytes);
        let opened = server
            .call("open_song", json!({"path": copy}))
            .await
            .unwrap();
        for (track, written) in (1..).zip(&written) {
            assert_eq!(
                &beats(&server, &opened["song"], track).await,
                written,
                "{path}"
            );
        }
    }
}

#[tokio::test]
async fn saves_a_song_with_another_structure() {
    let server = open(&test_songs::band()).await;
    for (tool, arguments) in [
        (
            "insert_measures",
            json!({"before": 3, "copy_from": 5, "copy_to": 6}),
        ),
        ("remove_measures", json!({"from": 1})),
        (
            "add_track",
            json!({"track": {"name": "Second"}, "position": 1}),
        ),
        ("reorder_tracks", json!({"order": [2, 1, 3, 4]})),
        (
            "merge_tracks",
            json!({"first": 1, "second": 2, "name": "Both"}),
        ),
        ("remove_tracks", json!({"tracks": [2, 3]})),
    ] {
        call(&server, tool, arguments)
            .await
            .unwrap_or_else(|error| panic!("{tool}: {error}"));
    }
    let before = overview(&server).await;
    let names = |song: &Value| -> Vec<Value> {
        let tracks = song["tracks"].as_array().unwrap().iter();
        tracks.map(|track| track["name"].clone()).collect()
    };
    assert_eq!(names(&before), ["Guitar", "Drums", "Both"]);
    assert_eq!(before["measures"], 9);
    let song = json!("song-1");
    for path in ["new.gp5", "new.gp"] {
        let saved = call(&server, "save_song", json!({"path": path}))
            .await
            .unwrap();
        assert_eq!(saved["nothing_lost"], true, "{saved}");
        let bytes = std::fs::read(server.workspace.path().join(path)).unwrap();
        let copy = format!("copy-{path}");
        server.write(&copy, &bytes);
        let opened = server
            .call("open_song", json!({"path": copy}))
            .await
            .unwrap();
        let arguments = json!({"song": opened["song"]});
        let after = server.call("read_song", arguments).await.unwrap();
        assert_eq!(names(&after), names(&before));
        assert_eq!(
            after["measure_changes"], before["measure_changes"],
            "{path}"
        );
        for track in 1..=3 {
            let expected = beats(&server, &song, track).await;
            assert_eq!(
                beats(&server, &opened["song"], track).await,
                expected,
                "{path}"
            );
        }
    }
}

/// A sequence of numbers that looks random and is the same in every run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % limit
    }
}

#[tokio::test]
async fn survives_damaged_files() {
    let server = open(&test_songs::band()).await;
    let healthy = overview(&server).await;
    let mut sources = Vec::new();
    for song in test_songs::all() {
        let gp5 = song.write((5, 1, 0), None).unwrap();
        let gp4 = song.write((4, 0, 6), None).unwrap();
        sources.extend([gp5, gp4, song.write_gpx().unwrap(), to_gp(&song)]);
    }
    for path in ["a.mscz", "a.musicxml", "a.score"] {
        call(&server, "save_song", json!({"path": path}))
            .await
            .unwrap();
        sources.push(std::fs::read(server.workspace.path().join(path)).unwrap());
    }
    let mut chance = Chance(1);
    let mut opened_files = 0;
    for _ in 0..1000 {
        let mut bytes = sources[chance.below(sources.len())].clone();
        if chance.below(4) == 0 {
            bytes.truncate(chance.below(bytes.len()));
        }
        for _ in 0..chance.below(8) {
            if !bytes.is_empty() {
                let at = chance.below(bytes.len());
                bytes[at] = u8::try_from(chance.below(256)).unwrap();
            }
        }
        server.write("damaged", &bytes);
        let Ok(opened) = server.call("open_song", json!({"path": "damaged"})).await else {
            continue;
        };
        opened_files += 1;
        let song = &opened["song"];
        for (tool, arguments) in [
            ("read_song", json!({"song": song})),
            ("read_measures", json!({"song": song, "track": 1})),
            ("analyze_structure", json!({"song": song})),
            (
                "export_midi",
                json!({"song": song, "path": "a.mid", "overwrite": true}),
            ),
            (
                "save_song",
                json!({"song": song, "path": "a.gp5", "overwrite": true, "accept_losses": true}),
            ),
        ] {
            // An error is fine, but there must be an answer.
            let _ = server.call(tool, arguments).await;
        }
        let close = json!({"song": song, "discard": true});
        server.call("close_song", close).await.unwrap();
    }
    assert!(
        (100..1000).contains(&opened_files),
        "{opened_files} could be opened"
    );
    assert_eq!(overview(&server).await, healthy);
}
