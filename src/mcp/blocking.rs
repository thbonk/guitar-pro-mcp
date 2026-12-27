//
//   blocking.rs
//   guitar_pro_mcp::mcp::blocking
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

//! Runs work that takes time or may panic away from the threads that answer the client.

use super::error::ToolError;

/// Runs `work` on a thread for blocking work.
///
/// # Errors
///
/// Returns the error of `work`, or [`ToolError::Crashed`] if it panicked.
pub(crate) async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ToolError> + Send + 'static,
) -> Result<T, ToolError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or(Err(ToolError::Crashed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Document;
    use crate::storage::{FileFormat, Gp5Version, encode};
    use crate::test_songs;

    async fn open(bytes: Vec<u8>) -> Result<String, ToolError> {
        run_blocking(move || Ok(Document::read("a", &bytes)?.0.song.name)).await
    }

    #[tokio::test]
    async fn turns_a_panic_into_an_error() {
        let result = run_blocking(|| -> Result<(), ToolError> { panic!("expected") }).await;
        assert!(matches!(result, Err(ToolError::Crashed)));
    }

    #[tokio::test]
    async fn survives_damaged_files() {
        let song = test_songs::band();
        let format = FileFormat::Gp5(Gp5Version::V5_10);
        let whole = encode(&song, format, &[]).unwrap().bytes;
        assert!(open(whole[..whole.len() / 2].to_vec()).await.is_err());
        // The reader of the crate panics on this file, which ends within the packed data.
        let gpx = [b"BCFZ".as_slice(), &2000i32.to_le_bytes(), &[0xff; 3]].concat();
        assert!(open(gpx).await.is_err());
        assert_eq!(open(whole).await.unwrap(), "Band");
    }
}
