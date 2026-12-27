//
//   main.rs
//   guitar_pro_mcp::main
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

//! Starts the MCP server for Guitar Pro files on stdin and stdout.

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use guitar_pro_mcp::mcp::GuitarProServer;
use guitar_pro_mcp::options::{self, Command, WORKSPACE_VARIABLE};
use rmcp::ServiceExt;
use rmcp::service::ServerInitializeError;
use tracing::level_filters::LevelFilter;

/// How long a running tool may take to finish after the client has gone.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(3);

fn main() -> ExitCode {
    let command = options::parse(
        std::env::args_os().skip(1),
        std::env::var_os(WORKSPACE_VARIABLE),
    );
    // Everything for people goes to stderr: stdout belongs to the protocol.
    let result = match command {
        Ok(Command::Help) => {
            eprint!("{}", options::HELP);
            Ok(())
        }
        Ok(Command::Version) => {
            eprintln!("guitar-pro-mcp {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Ok(Command::Serve { workspace }) => serve(&workspace),
        Err(error) => Err(error.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("guitar-pro-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the server until the client closes stdin.
fn serve(workspace: &Path) -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(LevelFilter::WARN)
        .init();
    let server = GuitarProServer::new(workspace)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(async {
        match server.serve(rmcp::transport::stdio()).await {
            Ok(service) => service.waiting().await.map(drop).map_err(Into::into),
            Err(ServerInitializeError::ConnectionClosed(_)) => Ok(()),
            Err(error) => Err(error.into()),
        }
    });
    runtime.shutdown_timeout(SHUTDOWN_LIMIT);
    result
}
