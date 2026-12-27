//
//   options.rs
//   guitar_pro_mcp::options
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

//! Command line options and the environment variable for the workspace.

use std::ffi::OsString;
use std::path::PathBuf;

/// Environment variable that names the workspace if the option `--workspace` is missing.
pub const WORKSPACE_VARIABLE: &str = "GUITAR_PRO_MCP_WORKSPACE";

/// Text shown for `--help`.
pub const HELP: &str = "\
MCP server for Guitar Pro files. It speaks the Model Context Protocol over stdin and stdout.

Usage: guitar-pro-mcp [--workspace <DIR>]

Options:
  --workspace <DIR>  Only read and write files in this directory. Default: the environment
                     variable GUITAR_PRO_MCP_WORKSPACE, otherwise the current directory
  --help             Show this help
  --version          Show the version
";

/// What the program was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Run the server for the files in `workspace`.
    Serve { workspace: PathBuf },
    /// Show the help text.
    Help,
    /// Show the version.
    Version,
}

/// Why the command line cannot be used.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OptionsError {
    /// `--workspace` is the last argument.
    #[error("--workspace needs a directory")]
    MissingDirectory,
    /// An argument the program does not know.
    #[error("unknown argument {0:?}; use --help to see the options")]
    Unknown(OsString),
}

/// Reads the arguments (without the program name) and the value of [`WORKSPACE_VARIABLE`].
///
/// # Errors
///
/// Fails if an argument is unknown or `--workspace` has no value.
pub fn parse(
    arguments: impl IntoIterator<Item = OsString>,
    variable: Option<OsString>,
) -> Result<Command, OptionsError> {
    let mut arguments = arguments.into_iter();
    let mut workspace = variable.filter(|value| !value.is_empty());
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--help") => return Ok(Command::Help),
            Some("--version") => return Ok(Command::Version),
            Some("--workspace") => {
                workspace = Some(arguments.next().ok_or(OptionsError::MissingDirectory)?);
            }
            Some(text) if text.starts_with("--workspace=") => {
                workspace = text.strip_prefix("--workspace=").map(OsString::from);
            }
            _ => return Err(OptionsError::Unknown(argument)),
        }
    }
    Ok(Command::Serve {
        workspace: workspace.map_or_else(|| PathBuf::from("."), PathBuf::from),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strings(arguments: &[&str], variable: Option<&str>) -> Result<Command, OptionsError> {
        parse(
            arguments.iter().map(OsString::from),
            variable.map(OsString::from),
        )
    }

    fn serve(workspace: &str) -> Result<Command, OptionsError> {
        Ok(Command::Serve {
            workspace: PathBuf::from(workspace),
        })
    }

    #[test]
    fn option_wins_over_the_variable() {
        assert_eq!(parse_strings(&["--workspace", "a"], Some("b")), serve("a"));
        assert_eq!(parse_strings(&["--workspace=a"], Some("b")), serve("a"));
    }

    #[test]
    fn uses_the_variable_without_an_option() {
        assert_eq!(parse_strings(&[], Some("b")), serve("b"));
    }

    #[test]
    fn uses_the_current_directory_by_default() {
        assert_eq!(parse_strings(&[], None), serve("."));
        assert_eq!(
            parse_strings(&[], Some("")),
            serve("."),
            "an empty variable counts as unset"
        );
    }

    #[test]
    fn recognises_help_and_version() {
        assert_eq!(parse_strings(&["--help"], None), Ok(Command::Help));
        assert_eq!(parse_strings(&["--version"], None), Ok(Command::Version));
    }

    #[test]
    fn rejects_incomplete_and_unknown_arguments() {
        assert_eq!(
            parse_strings(&["--workspace"], None),
            Err(OptionsError::MissingDirectory)
        );
        assert_eq!(
            parse_strings(&["--port"], None),
            Err(OptionsError::Unknown("--port".into()))
        );
    }
}
