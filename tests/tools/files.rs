//
//   files.rs
//   tools::files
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

//! The tools for MIDI, metadata, attachments and layout files.

use serde_json::{Value, json};

use super::measures::open_gp;
use super::tracks::{call, open, section};
use super::{TestServer, test_songs};

fn read(server: &TestServer, path: &str) -> Vec<u8> {
    std::fs::read(server.workspace.path().join(path)).unwrap()
}

fn files(server: &TestServer) -> Vec<String> {
    let entries = std::fs::read_dir(server.workspace.path()).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

/// The events of a track of a MIDI file: tick, status byte and data.
type Events = Vec<(u32, u8, Vec<u8>)>;

/// Reads a MIDI file. Meta events have their type as the first byte of the data.
fn midi(bytes: &[u8]) -> Vec<Events> {
    fn number(bytes: &mut &[u8]) -> u32 {
        let mut value = 0;
        loop {
            let (first, rest) = bytes.split_first().unwrap();
            *bytes = rest;
            value = value << 7 | u32::from(first & 0x7f);
            if first & 0x80 == 0 {
                return value;
            }
        }
    }
    assert_eq!(&bytes[..4], b"MThd");
    assert_eq!(bytes[12..14], 960u16.to_be_bytes(), "ticks of a quarter");
    let mut rest = &bytes[14..];
    let mut tracks = Vec::new();
    while !rest.is_empty() {
        assert_eq!(&rest[..4], b"MTrk");
        let length = u32::from_be_bytes(rest[4..8].try_into().unwrap()) as usize;
        let mut track = &rest[8..8 + length];
        rest = &rest[8 + length..];
        let (mut tick, mut status) = (0, 0);
        let mut events = Vec::new();
        while !track.is_empty() {
            tick += number(&mut track);
            if track[0] & 0x80 != 0 {
                status = track[0];
                track = &track[1..];
            }
            let mut data = Vec::new();
            let length = match status {
                0xff => {
                    data.push(track[0]);
                    track = &track[1..];
                    number(&mut track) as usize
                }
                0xf0 | 0xf7 => number(&mut track) as usize,
                0xc0..=0xdf => 1,
                _ => 2,
            };
            data.extend(&track[..length]);
            track = &track[length..];
            events.push((tick, status, data));
        }
        tracks.push(events);
    }
    tracks
}

/// Tick, channel and key of all notes of a MIDI file.
fn notes(bytes: &[u8]) -> Vec<(u32, u8, u8)> {
    let events = midi(bytes).into_iter().flatten();
    let notes = events.filter(|(_, status, data)| status & 0xf0 == 0x90 && data[1] > 0);
    let mut notes: Vec<_> = notes
        .map(|(tick, status, data)| (tick, status & 0x0f, data[0]))
        .collect();
    notes.sort_unstable();
    notes
}

async fn export(server: &TestServer, mut arguments: Value) -> Vec<u8> {
    arguments["path"] = json!("out.mid");
    arguments["overwrite"] = json!(true);
    call(server, "export_midi", arguments).await.unwrap();
    read(server, "out.mid")
}

fn melodies(count: i16) -> guitarpro::Song {
    let bars: Vec<_> = (0..count).map(test_songs::melody).collect();
    let headers = vec![test_songs::header(4, 4); bars.len()];
    let track = test_songs::track("Guitar", &test_songs::GUITAR, 25, bars);
    test_songs::song("Melodies", headers, vec![track])
}

#[tokio::test]
async fn plays_repeats_and_tempo_changes() {
    let mut song = melodies(8);
    song.measure_headers[0].repeat_open = true;
    song.measure_headers[3].repeat_close = 1;
    let server = open(&song).await;
    let change = json!({"from": 5, "tempo": 90});
    let arguments = json!({"changes": [change]});
    call(&server, "update_measures", arguments).await.unwrap();
    let bytes = export(&server, json!({})).await;
    let notes = notes(&bytes);
    assert_eq!(notes.len(), 12 * 4);
    assert_eq!(notes.last().unwrap().0, 11 * 3840 + 3 * 960);
    let events = midi(&bytes).into_iter().flatten();
    let tempos: Vec<_> = events
        .filter(|(_, status, data)| *status == 0xff && data[0] == 0x51)
        .map(|(tick, _, data)| (tick, u32::from_be_bytes([0, data[1], data[2], data[3]])))
        .collect();
    assert_eq!(tempos, [(0, 500_000), (8 * 3840, 666_667)]);
}

#[tokio::test]
async fn refuses_songs_that_play_too_long() {
    let mut song = melodies(90);
    song.measure_headers[0].repeat_open = true;
    song.measure_headers[89].repeat_close = 126;
    let server = open(&song).await;
    let error = call(&server, "export_midi", json!({"path": "out.mid"}))
        .await
        .unwrap_err();
    assert!(error.contains("10,000 measures"), "{error}");
    assert_eq!(files(&server), ["song.gp5"]);
}

#[tokio::test]
async fn exports_with_options() {
    let server = open(&test_songs::band()).await;
    let whole = notes(&export(&server, json!({})).await);
    let is_drum = |note: &&(u32, u8, u8)| note.1 == 9;
    assert!(whole.iter().any(|note| is_drum(&note)));
    let moved = notes(&export(&server, json!({"transpose": 3})).await);
    let expected: Vec<_> = whole
        .iter()
        .map(|&(tick, channel, key)| (tick, channel, if channel == 9 { key } else { key + 3 }))
        .collect();
    assert_eq!(moved, expected);
    let mix = json!([{"track": 2, "volume": 50}]);
    let bass = export(&server, json!({"tracks": [2], "mix": mix})).await;
    let keys: Vec<_> = notes(&bass).iter().map(|note| note.2).collect();
    assert_eq!(keys.len(), 4 * 8 + 4 * 6);
    assert!(keys.iter().all(|key| *key < 40), "only the bass");
    let controls: Vec<_> = midi(&bass)
        .into_iter()
        .flatten()
        .filter(|(_, status, data)| status & 0xf0 == 0xb0 && [7, 10].contains(&data[0]))
        .map(|(_, _, data)| data)
        .collect();
    assert_eq!(controls, [[7, 50], [10, 64]]);
    let read = call(&server, "read_measures", json!({"track": 1})).await;
    let first = &read.unwrap()["measures"][0]["beats"][0]["notes"][0];
    assert_eq!(first["fret"], 0, "the song is unchanged");
}

#[tokio::test]
async fn exports_lyrics_on_request() {
    let server = open_gp(&test_songs::lyrics()).await;
    let words = |bytes: &[u8]| {
        let events = midi(bytes).into_iter().flatten();
        events
            .filter(|(_, status, data)| *status == 0xff && data[0] == 5)
            .count()
    };
    assert_eq!(words(&export(&server, json!({})).await), 3);
    assert_eq!(words(&export(&server, json!({"lyrics": false})).await), 0);
}

#[tokio::test]
async fn refuses_wrong_options() {
    let server = open(&test_songs::band()).await;
    server.write("old.mid", b"old");
    for (arguments, expected) in [
        (json!({"path": "a.mid", "tracks": [4]}), "tracks 1 to 3"),
        (
            json!({"path": "a.mid", "tracks": [1, 1]}),
            "track 1 is listed twice",
        ),
        (json!({"path": "a.mid", "transpose": 99}), "-36 to 36"),
        (
            json!({"path": "a.mid", "mix": [{"track": 1, "pan": 200}]}),
            "0 to 127",
        ),
        (json!({"path": "a.gp5"}), ".mid"),
        (json!({"path": "old.mid"}), "overwrite"),
    ] {
        let error = call(&server, "export_midi", arguments).await.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(files(&server), ["old.mid", "song.gp5"]);
    assert_eq!(read(&server, "old.mid"), b"old");
}

/// The files in a ZIP archive.
fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut entry = archive.by_index(index).unwrap();
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut content).unwrap();
            (entry.name().unwrap().into_owned(), content)
        })
        .collect()
}

#[tokio::test]
async fn changes_only_the_metadata() {
    let server = TestServer::start().await;
    let source = test_songs::with_backing_track();
    server.write("song.gp", &source);
    let arguments = json!({"path": "song.gp", "title": "New <title>", "notices": ["a", "b"]});
    let changed = server
        .call("update_file_metadata", arguments)
        .await
        .unwrap();
    assert_eq!(
        changed["fields"],
        json!({"title": {"old": "Band", "new": "New <title>"}, "notices": {"old": "", "new": "a\nb"}})
    );
    let (before, after) = (unzip(&source), unzip(&read(&server, "song.gp")));
    assert_eq!(before.len(), after.len());
    for ((name, before), (new_name, after)) in before.iter().zip(&after) {
        assert_eq!(name, new_name);
        if name == "Content/score.gpif" {
            let tail = |score: &[u8]| {
                let score = String::from_utf8(score.to_vec()).unwrap();
                score[score.find("</Score>").unwrap()..].to_owned()
            };
            assert_eq!(tail(before), tail(after), "music and sync points");
        } else {
            assert_eq!(before, after, "{name}");
        }
    }
    let opened = server.call("open_song", json!({"path": "song.gp"})).await;
    assert_eq!(opened.unwrap()["title"], "New <title>");
}

#[tokio::test]
async fn refuses_metadata_changes_that_are_not_possible() {
    let server = open(&test_songs::band()).await;
    let open_file = json!({"path": "song.gp5", "title": "New"});
    let error = server.call("update_file_metadata", open_file).await;
    let error = error.unwrap_err();
    assert!(
        error.contains("update_song") && error.contains("close_song"),
        "{error}"
    );
    let saved = call(&server, "save_song", json!({"path": "song.mscz"})).await;
    saved.unwrap();
    server.write(
        "song.gp4",
        &test_songs::band().write((4, 0, 6), None).unwrap(),
    );
    server.write("notes.txt", b"text");
    for (arguments, expected) in [
        (
            json!({"path": "song.mscz", "title": "a", "instructions": "slowly"}),
            [
                "instructions",
                "title, subtitle, artist, album, music, words, copyright",
            ],
        ),
        (
            json!({"path": "song.gp4", "words": "me"}),
            ["words", "transcriber, instructions, notices"],
        ),
        (json!({"path": "song.gp4"}), ["at least one", ""]),
        (
            json!({"path": "notes.txt", "title": "a"}),
            ["notes.txt", ""],
        ),
        (
            json!({"path": "no.gp", "title": "a"}),
            ["does not exist", ""],
        ),
    ] {
        let before = files(&server)
            .iter()
            .map(|file| read(&server, file))
            .collect::<Vec<_>>();
        let error = server.call("update_file_metadata", arguments).await;
        let error = error.unwrap_err();
        for part in expected {
            assert!(error.contains(part), "{error}");
        }
        let after = files(&server)
            .iter()
            .map(|file| read(&server, file))
            .collect::<Vec<_>>();
        assert!(before == after);
    }
}

#[tokio::test]
async fn extracts_a_backing_track() {
    let server = TestServer::start().await;
    server.write("song.gp", &test_songs::with_backing_track());
    std::fs::create_dir(server.workspace.path().join("audio")).unwrap();
    let opened = server.call("open_song", json!({"path": "song.gp"})).await;
    opened.unwrap();
    let arguments = json!({"name": "Content/Assets/track.mp3", "path": "audio/backing.mp3"});
    let written = call(&server, "extract_attachment", arguments.clone()).await;
    assert_eq!(written.unwrap()["bytes"], 1000);
    assert_eq!(read(&server, "audio/backing.mp3"), [7; 1000]);
    let error = call(&server, "extract_attachment", arguments).await;
    assert!(error.unwrap_err().contains("overwrite"));
    let unknown = json!({"name": "track.mp3", "path": "a.mp3"});
    let error = call(&server, "extract_attachment", unknown).await;
    assert!(error.unwrap_err().contains("Content/Assets/track.mp3"));
}

#[tokio::test]
async fn never_uses_the_name_of_an_attachment_as_a_path() {
    let server = open(&test_songs::band()).await;
    let saved = call(&server, "save_song", json!({"path": "plain.mscz"})).await;
    saved.unwrap();
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let entries = unzip(&read(&server, "plain.mscz"));
    let evil = ("../../evil.sh".to_owned(), b"evil".to_vec());
    for (name, content) in entries.into_iter().chain([evil]) {
        writer.start_file(&name, options).unwrap();
        std::io::Write::write_all(&mut writer, &content).unwrap();
    }
    server.write("evil.mscz", &writer.finish().unwrap().into_inner());
    let opened = server.call("open_song", json!({"path": "evil.mscz"})).await;
    let id = opened.unwrap()["song"].clone();
    let before = files(&server).len();
    let arguments = json!({"song": id, "name": "../../evil.sh", "path": "out.bin"});
    server.call("extract_attachment", arguments).await.unwrap();
    assert_eq!(read(&server, "out.bin"), b"evil");
    assert_eq!(files(&server).len(), before + 1);
    let outside = json!({"song": id, "name": "../../evil.sh", "path": "../out.bin"});
    let error = server.call("extract_attachment", outside).await;
    assert!(error.unwrap_err().contains("outside the workspace"));
}

#[tokio::test]
async fn writes_and_shows_a_layout() {
    let server = open(&melodies(12)).await;
    assert_eq!(section(&server, "layout").await["file"], Value::Null);
    let layout = json!({
        "line_breaks_after": [4, 8], "page_breaks_after": [6], "staff_spacing": 1.5, "zoom": 0.5,
        "hidden_tracks": [1], "track_heights": [{"track": 1, "height": 40}],
    });
    let written = call(&server, "write_layout", json!({"layout": layout})).await;
    assert_eq!(written.unwrap()["path"], "song.msorlayout");
    let mut expected = layout.clone();
    expected["file"] = json!("song.msorlayout");
    expected["matches_song_file"] = json!(true);
    assert_eq!(section(&server, "layout").await, expected);
    let overview = call(&server, "read_song", json!({})).await.unwrap();
    assert_eq!(overview["more_sections"], json!(["layout"]));
    let error = call(&server, "write_layout", json!({"layout": layout})).await;
    assert!(error.unwrap_err().contains("overwrite"));
    call(&server, "update_song", json!({"title": "New"}))
        .await
        .unwrap();
    let arguments = json!({"layout": layout, "overwrite": true});
    let error = call(&server, "write_layout", arguments).await.unwrap_err();
    assert!(error.contains("save_song"), "{error}");
    let saved = call(
        &server,
        "save_song",
        json!({"overwrite": true, "accept_losses": true}),
    )
    .await;
    saved.unwrap();
    assert_eq!(section(&server, "layout").await["matches_song_file"], false);
}

#[tokio::test]
async fn refuses_layouts_that_do_not_suit_the_song() {
    let server = open(&melodies(4)).await;
    for (layout, expected) in [
        (json!({}), "at least one"),
        (
            json!({"line_breaks_after": [4]}),
            "measure 4 is the last one",
        ),
        (json!({"line_breaks_after": [9]}), "measures 1 to 4"),
        (json!({"hidden_tracks": [2]}), "tracks 1 to 1"),
        (json!({"zoom": 0}), "zoom"),
    ] {
        let error = call(&server, "write_layout", json!({"layout": layout})).await;
        let error = error.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    let created = server.call("create_song", json!({})).await.unwrap();
    let arguments = json!({"song": created["song"], "layout": {"zoom": 2}});
    let error = server.call("write_layout", arguments).await.unwrap_err();
    assert!(error.contains("save_song"), "{error}");
    server.write("song.msorlayout", b"no layout");
    let section = section(&server, "layout").await;
    assert!(section["problem"].as_str().unwrap().contains("layout file"));
}
