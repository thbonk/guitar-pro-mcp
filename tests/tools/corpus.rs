//
//   corpus.rs
//   tools::corpus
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

//! Tests with real song files. They only run if `GUITAR_PRO_MCP_CORPUS` names a folder with them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::TestServer;

const EXTENSIONS: [&str; 8] = [
    "gp3", "gp4", "gp5", "gpx", "gp", "mscz", "musicxml", "score",
];
const SECTIONS: [&str; 5] = [
    "mixer",
    "notation",
    "lyrics",
    "chord_diagrams",
    "page_setup",
];

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let extension = path.extension().and_then(|extension| extension.to_str());
        let extension = extension.unwrap_or_default().to_lowercase();
        if path.is_dir() {
            collect(&path, files);
        } else if EXTENSIONS.contains(&extension.as_str()) {
            files.push(path);
        }
    }
}

/// The song files of the corpus, or none if the variable is not set.
fn corpus() -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(folder) = std::env::var_os("GUITAR_PRO_MCP_CORPUS") {
        collect(Path::new(&folder), &mut files);
        assert!(!files.is_empty(), "the corpus has no song files");
        files.sort();
    }
    files
}

/// Everything that `read_measures` shows of a track.
async fn measures(server: &TestServer, song: &Value, track: usize) -> Vec<Value> {
    let mut all = Vec::new();
    let mut from = json!(1);
    loop {
        let arguments = json!({"song": song, "track": track, "from": from, "count": 32});
        let mut read = server.call("read_measures", arguments).await.unwrap();
        let entries = read["measures"].as_array_mut().unwrap();
        let last = entries.last().unwrap()["measure"].as_u64().unwrap();
        all.append(entries);
        if read["end_of_song"] == true {
            return all;
        }
        let next = &read["incomplete_continue_from"];
        from = if next.is_null() {
            json!(last + 1)
        } else {
            next.clone()
        };
    }
}

async fn open(server: &TestServer, name: &str) -> Result<(Value, usize), String> {
    let opened = server.call("open_song", json!({"path": name})).await?;
    let song = opened["song"].clone();
    let tracks = opened["tracks"].as_array().unwrap().len();
    Ok((song, tracks))
}

async fn close(server: &TestServer, song: &Value) {
    let arguments = json!({"song": song, "discard": true});
    server.call("close_song", arguments).await.unwrap();
}

/// Copies a file into the workspace and opens it. Files that cannot be read are fine if the error
/// says why.
async fn open_file(server: &TestServer, file: &Path) -> Option<(Value, usize)> {
    let extension = file.extension().unwrap().to_str().unwrap();
    let name = format!("source.{extension}");
    server.write(&name, &std::fs::read(file).unwrap());
    match open(server, &name).await {
        Ok(opened) => Some(opened),
        Err(error) => {
            eprintln!("{}: {error}", file.display());
            assert!(!error.contains("internal error"), "{}", file.display());
            None
        }
    }
}

#[tokio::test]
async fn writes_measures_back_unchanged() {
    let server = TestServer::start().await;
    let mut problems = Vec::new();
    for file in corpus() {
        let Some((song, tracks)) = open_file(&server, &file).await else {
            continue;
        };
        for track in 1..=tracks {
            let before = measures(&server, &song, track).await;
            let written: Vec<_> = before
                .iter()
                .filter(|entry| entry["beats"].is_array())
                .collect();
            for part in written.chunks(64) {
                let arguments = json!({
                    "song": song, "track": track, "measures": part, "allow_incomplete": true,
                });
                if let Err(error) = server.call("write_measures", arguments).await {
                    problems.push(format!("{}, track {track}: {error}", file.display()));
                }
            }
            let after = measures(&server, &song, track).await;
            if let Some((before, after)) = before
                .iter()
                .zip(&after)
                .find(|(before, after)| before != after)
            {
                problems.push(format!(
                    "{}, track {track}:\n  {before}\n  {after}",
                    file.display()
                ));
            }
        }
        close(&server, &song).await;
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// Parts of a song whose attributes have names of their own in the report.
const CONTAINERS: [&str; 8] = [
    "song",
    "mixer",
    "notation",
    "tracks",
    "measure_changes",
    "beats",
    "notes",
    "change",
];

/// The names of all attributes that differ, with a value of each side.
fn differences(name: &str, before: &Value, after: &Value, found: &mut BTreeMap<String, String>) {
    let empty = serde_json::Map::new();
    match (before, after) {
        _ if before == after => {}
        // MuseScore files do not contain the usual volume, and the crate reads another one then.
        _ if name == "volume" && *before == 104 && *after == 95 => {}
        // Damaged files have percussion tracks with an impossible number of frets.
        _ if name == "frets" && before.as_u64() > Some(36) => {}
        // The crate reads the transcriber from a field that it also uses for other names.
        _ if name == "transcriber" && before.is_null() => {}
        // Without a mark the measure has the notes that the mark stands for.
        (Value::Object(marked), Value::Object(_))
            if marked.contains_key("simile_mark") && after["simile_mark"].is_null() => {}
        // Guitar Pro 3 to 5 store grace beats in the notes that follow them.
        (Value::Array(beats), Value::Array(_))
            if name == "beats" && beats.iter().any(|beat| !beat["grace"].is_null()) => {}
        (Value::Object(_), Value::Object(_) | Value::Null) | (Value::Null, Value::Object(_))
            if name.contains(' ') || CONTAINERS.contains(&name) =>
        {
            let sides = [before, after].map(|side| side.as_object().unwrap_or(&empty));
            let names: BTreeSet<_> = sides.iter().flat_map(|side| side.keys()).collect();
            for name in names {
                let [before, after] = sides.map(|side| side.get(name).unwrap_or(&Value::Null));
                differences(name, before, after, found);
            }
        }
        (Value::Array(before), Value::Array(after))
            if before.len() == after.len() && CONTAINERS.contains(&name) =>
        {
            for (before, after) in before.iter().zip(after) {
                differences(name, before, after, found);
            }
        }
        _ => {
            found.insert(name.to_owned(), format!("{before} -> {after}"));
        }
    }
}

/// Whether the report mentions an attribute.
fn mentions(lost: &BTreeSet<String>, name: &str) -> bool {
    // These stand for everything in the beats that they contain.
    let whole = ["beats", "voices", "beats.notes", "tracks", "measures"];
    let other = match name {
        "chord_diagrams" => "chord",
        "lyrics" => "syllables",
        name => name,
    };
    lost.iter().any(|what| {
        let mut parts = what.split('.');
        whole.contains(&what.as_str()) || parts.any(|part| part == name || part == other)
    })
}

/// Whether an entry has nothing but rests.
fn is_silent(entry: &Value) -> bool {
    let form = ["duration", "dots", "tuplet", "empty"];
    let is_rest = |beat: &Value| {
        let names = beat.as_object().unwrap().keys();
        names.into_iter().all(|name| form.contains(&name.as_str()))
    };
    let beats = entry["beats"].as_array();
    entry["rest"] == true || beats.is_some_and(|beats| beats.iter().all(is_rest))
}

/// Entries of a list by measure and voice, so that a missing entry does not move the others.
fn by_measure(entries: Vec<Value>) -> Value {
    let entries = entries.into_iter().filter(|entry| !is_silent(entry));
    let entries = entries.map(|mut entry| {
        let object = entry.as_object_mut().unwrap();
        let place = ["measure", "voice"].map(|name| object.remove(name).unwrap_or(json!(1)));
        for beat in object
            .get_mut("beats")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(notes) = beat["notes"].as_array_mut() {
                notes.sort_by_key(|note| note["string"].as_u64());
            }
        }
        (format!("{} {}", place[0], place[1]), entry)
    });
    Value::Object(entries.collect())
}

/// What the reading tools show of a song.
async fn view(server: &TestServer, song: &Value, tracks: usize) -> Value {
    let mut read = server
        .call("read_song", json!({"song": song}))
        .await
        .unwrap();
    let object = read.as_object_mut().unwrap();
    for name in ["song", "file", "format", "unsaved_changes", "more_sections"] {
        object.remove(name);
    }
    for section in SECTIONS {
        let arguments = json!({"song": song, "sections": [section]});
        let mut details = server.call("read_song", arguments).await.unwrap();
        read[section] = details[section].take();
    }
    // The syllables of the beats show where the lyrics are.
    for line in read["lyrics"].as_array_mut().into_iter().flatten() {
        line["from_measure"].take();
        line["text"] = json!(line["text"].as_str().unwrap().trim());
    }
    if let Value::Array(changes) = read["measure_changes"].take() {
        read["measure_changes"] = by_measure(changes);
    }
    for track in 1..=tracks {
        let measures = measures(server, song, track).await;
        read[format!("measures of track {track}")] = by_measure(measures);
    }
    read
}

#[tokio::test]
async fn reports_every_difference_after_saving() {
    let server = TestServer::start().await;
    let mut problems = Vec::new();
    for file in corpus() {
        let Some((song, tracks)) = open_file(&server, &file).await else {
            continue;
        };
        let before = view(&server, &song, tracks).await;
        for extension in EXTENSIONS {
            let path = format!("copy.{extension}");
            let arguments = json!({
                "song": song, "path": path, "overwrite": true, "accept_losses": true,
            });
            let place = format!("{} as {extension}", file.display());
            let saved = match server.call("save_song", arguments).await {
                Ok(saved) => saved,
                Err(error) => {
                    eprintln!("{place}: {error}");
                    if error.contains("internal error") {
                        problems.push(format!("{place}: {error}"));
                    }
                    continue;
                }
            };
            let (copy, copied_tracks) = match open(&server, &path).await {
                Ok(opened) => opened,
                Err(error) => {
                    if saved["warning"].is_null() {
                        problems.push(format!("{place}: {error}"));
                    }
                    continue;
                }
            };
            let after = view(&server, &copy, copied_tracks).await;
            let mut found = BTreeMap::new();
            differences("song", &before, &after, &mut found);
            let lost = saved["lost"].as_array().into_iter().flatten();
            let lost: BTreeSet<_> = lost
                .map(|loss| loss["what"].as_str().unwrap().to_owned())
                .collect();
            found.retain(|name, _| !mentions(&lost, name));
            for (name, values) in found {
                let values: String = values.chars().take(200).collect();
                problems.push(format!("{place}: {name}: {values} not in {lost:?}"));
            }
            close(&server, &copy).await;
        }
        close(&server, &song).await;
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
