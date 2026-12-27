//
//   process.rs
//   process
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

//! Runs the real program and talks to it over its standard streams.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn start(workspace: &std::path::Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_guitar-pro-mcp"))
        .arg("--workspace")
        .arg(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn wait(child: &mut Child, limit: Duration) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > limit {
            child.kill().unwrap();
            panic!("the program still runs after {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn answers_initialize_and_ends_when_stdin_is_closed() {
    let workspace = tempfile::tempdir().unwrap();
    let mut child = start(workspace.path());
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}
    }});
    writeln!(stdin, "{request}").unwrap();

    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let answer: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(answer["result"]["serverInfo"]["name"], "guitar-pro-mcp");
    assert_eq!(
        answer["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(answer["result"]["capabilities"]["tools"].is_object());

    drop(stdin);
    assert_eq!(wait(&mut child, Duration::from_secs(5)).code(), Some(0));
}

#[test]
fn ends_normally_when_stdin_is_closed_at_once() {
    let workspace = tempfile::tempdir().unwrap();
    let mut child = start(workspace.path());
    drop(child.stdin.take());
    assert_eq!(wait(&mut child, Duration::from_secs(5)).code(), Some(0));
}

#[test]
fn refuses_a_workspace_that_is_missing_or_not_a_directory() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("song.gp5");
    std::fs::write(&file, b"").unwrap();
    for workspace in [folder.path().join("missing"), file] {
        let output = start(&workspace).wait_with_output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(
            message.contains(&workspace.display().to_string()),
            "{message}"
        );
    }
}

/// A client that sends one request after the other and checks every line of the server.
struct Client {
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    last_id: u64,
}

impl Client {
    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: &Value) -> Value {
        self.last_id += 1;
        let request =
            json!({"jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params});
        self.send(&request);
        loop {
            let mut line = String::new();
            assert!(
                self.stdout.read_line(&mut line).unwrap() > 0,
                "the server ended"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(message["jsonrpc"], "2.0", "{line}");
            if message["id"] == self.last_id {
                assert!(message["error"].is_null(), "{line}");
                return message["result"].clone();
            }
        }
    }

    /// Calls a tool and returns whether it succeeded, and its text.
    fn call(&mut self, tool: &str, arguments: &Value) -> (bool, String) {
        let params = json!({"name": tool, "arguments": arguments});
        let result = self.request("tools/call", &params);
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (result["isError"] != true, text)
    }
}

#[test]
fn every_line_is_a_message_whatever_is_called() {
    let workspace = tempfile::tempdir().unwrap();
    let song = json!({"song": "song-1"});
    let with = |extra: Value| {
        let mut arguments = song.clone();
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        arguments
    };
    let beat =
        json!({"duration": 1, "notes": [{"string": 1, "fret": 3}, {"string": 2, "fret": 5}]});
    let calls = [
        ("create_song", json!({"title": "One", "measures": 4})),
        ("add_track", with(json!({"track": {"name": "Second"}}))),
        ("add_track", with(json!({"track": {"name": "Third"}}))),
        ("update_track", with(json!({"track": 3, "name": "Last"}))),
        (
            "write_measures",
            with(json!({"track": 1, "measures": [
                {"measure": 1, "beats": [beat]}, {"measure": 2, "beats": [beat]},
            ]})),
        ),
        ("update_song", with(json!({"artist": "Nobody"}))),
        (
            "update_measures",
            with(json!({"changes": [{"from": 2, "tempo": 90}]})),
        ),
        ("insert_measures", with(json!({"count": 2}))),
        ("remove_measures", with(json!({"from": 6}))),
        ("apply_simile_marks", with(json!({"track": 1}))),
        (
            "apply_simile_marks",
            with(json!({"track": 1, "expand": true})),
        ),
        ("add_fingering", with(json!({"track": 1}))),
        (
            "set_chords",
            with(json!({"track": 1, "chords": [{"measure": 1, "name": "Am"}]})),
        ),
        (
            "set_lyrics",
            with(json!({"track": 1, "lines": [{"text": "la la"}]})),
        ),
        ("copy_lyrics", with(json!({"from": 1, "to": [2]}))),
        ("reorder_tracks", with(json!({"order": [1, 3, 2]}))),
        ("merge_tracks", with(json!({"first": 1, "second": 2}))),
        ("remove_tracks", with(json!({"tracks": [2]}))),
        ("read_song", song.clone()),
        ("read_measures", with(json!({"track": 1}))),
        ("analyze_harmony", with(json!({"track": 1}))),
        ("analyze_structure", song.clone()),
        ("analyze_playability", with(json!({"track": 1}))),
        (
            "find_positions",
            with(json!({"track": 1, "measure": 1, "beat": 1})),
        ),
        ("save_song", with(json!({"path": "one.gp"}))),
        ("write_layout", with(json!({"layout": {"zoom": 2}}))),
        ("export_midi", with(json!({"path": "one.mid"}))),
        (
            "save_song",
            with(json!({"path": "two.gp5", "accept_losses": true})),
        ),
        ("open_song", json!({"path": "two.gp5"})),
        ("compare_songs", with(json!({"other": "song-2"}))),
        ("close_song", json!({"song": "song-2"})),
        (
            "update_file_metadata",
            json!({"path": "two.gp5", "title": "Two"}),
        ),
        ("list_songs", json!({})),
    ];
    let mut child = start(workspace.path());
    let mut client = Client {
        stdin: child.stdin.take().unwrap(),
        stdout: BufReader::new(child.stdout.take().unwrap()),
        last_id: 0,
    };
    let params = json!({
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}
    });
    client.request("initialize", &params);
    client.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    for (tool, arguments) in &calls {
        let (success, text) = client.call(tool, arguments);
        assert!(success, "{tool}: {text}");
    }
    // The server still has the original open.
    std::fs::copy(
        workspace.path().join("one.gp"),
        workspace.path().join("copy.gp"),
    )
    .unwrap();
    let copy = std::fs::File::options()
        .read(true)
        .write(true)
        .open(workspace.path().join("copy.gp"));
    let mut archive = zip::ZipWriter::new_append(copy.unwrap()).unwrap();
    let options = zip::write::SimpleFileOptions::default();
    archive
        .start_file("Content/Assets/one.mp3", options)
        .unwrap();
    archive.write_all(b"music").unwrap();
    archive.finish().unwrap();
    let (success, text) = client.call("open_song", &json!({"path": "copy.gp"}));
    assert!(success, "{text}");
    let opened: Value = serde_json::from_str(&text).unwrap();
    let attachment = json!({
        "song": opened["song"], "name": "Content/Assets/one.mp3", "path": "one.mp3",
    });
    let (success, text) = client.call("extract_attachment", &attachment);
    assert!(success, "{text}");
    let list = client.request("tools/list", &json!({}));
    for tool in list["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let called = calls.iter().any(|(tool, _)| *tool == name) || name == "extract_attachment";
        assert!(called, "{name} was not called");
    }
    let whole = std::fs::read(workspace.path().join("two.gp5")).unwrap();
    std::fs::write(workspace.path().join("half.gp5"), &whole[..whole.len() / 2]).unwrap();
    let clipboard = [b"\x1aCLIPBOARD GUITAR PRO 5.0 [c6]\0".as_slice(), &[1; 200]].concat();
    std::fs::write(workspace.path().join("clipboard.gp5"), clipboard).unwrap();
    for path in ["half.gp5", "clipboard.gp5"] {
        let (success, text) = client.call("open_song", &json!({"path": path}));
        assert!(!success && text.contains(path), "{text}");
    }
    drop(client);
    assert_eq!(wait(&mut child, Duration::from_secs(5)).code(), Some(0));
}
