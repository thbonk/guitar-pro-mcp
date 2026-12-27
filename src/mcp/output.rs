//
//   output.rs
//   guitar_pro_mcp::mcp::output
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

//! Results and errors as the client sees them.

use rmcp::ErrorData;
use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;

use super::error::ToolError;

/// The most bytes of a result.
pub(crate) const MAX_RESULT_BYTES: usize = 24_000;

/// Turns the outcome of a tool into its result. Errors are results, too, so that the client sees
/// the message.
///
/// # Errors
///
/// Never fails for the outcome of a tool.
pub(crate) fn reply<T: Serialize>(
    outcome: Result<T, ToolError>,
) -> Result<CallToolResult, ErrorData> {
    let outcome = outcome.map(|value| serde_json::to_string(&value));
    Ok(match outcome {
        Ok(Ok(json)) => CallToolResult::success(vec![ContentBlock::text(json)]),
        Ok(Err(error)) => CallToolResult::error(vec![ContentBlock::text(format!(
            "cannot write the result: {error}"
        ))]),
        Err(error) => {
            let message = match error.next_step() {
                Some(step) => format!("{error}. {step}"),
                None => error.to_string(),
            };
            CallToolResult::error(vec![ContentBlock::text(message)])
        }
    })
}

/// Keeps as many entries from the start as fit into `budget` bytes of JSON, but at least one.
/// Returns whether entries were removed.
pub(crate) fn cut_to_fit<T: Serialize>(entries: &mut Vec<T>, budget: usize) -> bool {
    let mut size = 2; // the brackets
    let fitting = entries.iter().take_while(|entry| {
        let entry = serde_json::to_string(entry).map_or(0, |json| json.len());
        size += entry + 1; // the comma
        size - 1 <= budget
    });
    let fitting = fitting.count().max(1);
    let cut = fitting < entries.len();
    entries.truncate(fitting);
    cut
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::DomainError;

    fn text(result: &CallToolResult) -> &str {
        &result.content[0].as_text().unwrap().text
    }

    #[test]
    fn writes_compact_json() {
        let result = reply(Ok(serde_json::json!({"a": [1, 2]}))).unwrap();
        assert_eq!(text(&result), r#"{"a":[1,2]}"#);
        assert_ne!(result.is_error, Some(true));
    }

    #[test]
    fn errors_come_with_a_next_step() {
        let id = "song-9".to_owned();
        let error = DomainError::UnknownSong { id };
        let result = reply::<()>(Err(error.into())).unwrap();
        assert_eq!(result.is_error, Some(true));
        assert_eq!(
            text(&result),
            "there is no open song with the id song-9. list_songs shows the open songs, open_song opens a file."
        );
    }

    #[test]
    fn cuts_between_entries() {
        let entries = || vec!["12345678"; 10]; // 10 bytes each, and a comma
        let mut all = entries();
        assert!(!cut_to_fit(&mut all, 111));
        assert_eq!(all.len(), 10);
        let mut some = entries();
        assert!(cut_to_fit(&mut some, 40));
        assert_eq!(some.len(), 3);
        assert!(serde_json::to_string(&some).unwrap().len() <= 40);
        let mut one = entries();
        assert!(cut_to_fit(&mut one, 5));
        assert_eq!(one.len(), 1);
    }
}
