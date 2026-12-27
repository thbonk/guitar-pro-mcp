//
//   main.rs
//   tools::main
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

//! Calls the tools through an MCP client in the same process.

mod analysis;
mod corpus;
mod files;
mod measures;
mod reading;
mod saving;
mod server;
mod songs;
#[expect(dead_code, reason = "the unit tests use the rest")]
#[path = "../../src/test_songs.rs"]
mod test_songs;
mod tracks;
mod words;

use std::time::Duration;

use guitar_pro_mcp::mcp::GuitarProServer;
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;

/// A tool that panics outside of `run_blocking` never answers.
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// A server with an empty workspace, and a client that is connected to it.
struct TestServer {
    client: RunningService<RoleClient, ()>,
    workspace: tempfile::TempDir,
}

impl TestServer {
    async fn start() -> Self {
        let workspace = tempfile::tempdir().unwrap();
        let server = GuitarProServer::new(workspace.path()).unwrap();
        let (near, far) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            let running = server.serve(far).await.unwrap();
            running.waiting().await.unwrap();
        });
        let client = ().serve(near).await.unwrap();
        Self { client, workspace }
    }

    /// The JSON of a result, or the message of a tool error.
    async fn call(&self, tool: &'static str, arguments: Value) -> Result<Value, String> {
        let Value::Object(arguments) = arguments else {
            panic!("arguments must be an object");
        };
        let request = CallToolRequestParams::new(tool).with_arguments(arguments);
        let answer = tokio::time::timeout(TIME_LIMIT, self.client.call_tool(request));
        let result = answer.await.expect("the server must answer").unwrap();
        let text = &result.content[0].as_text().unwrap().text;
        assert!(text.len() <= 24_000, "{tool} returned {} bytes", text.len());
        if result.is_error == Some(true) {
            Err(text.clone())
        } else {
            Ok(serde_json::from_str(text).unwrap())
        }
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.workspace.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}
