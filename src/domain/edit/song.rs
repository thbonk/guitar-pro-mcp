//
//   song.rs
//   guitar_pro_mcp::domain::edit::song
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

//! Metadata and page setup.

use guitarpro::PageSetup;
use guitarpro::Song;
use guitarpro::model::legacy::page::{
    HEADER_FOOTER_ALBUM, HEADER_FOOTER_ARTIST, HEADER_FOOTER_COPYRIGHT, HEADER_FOOTER_MUSIC,
    HEADER_FOOTER_PAGE_NUMBER, HEADER_FOOTER_SUBTITLE, HEADER_FOOTER_TITLE,
    HEADER_FOOTER_WORD_AND_MUSIC, HEADER_FOOTER_WORDS,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Texts that belong to a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SongText {
    Title,
    Subtitle,
    Artist,
    Album,
    Words,
    Music,
    Copyright,
    Transcriber,
    Instructions,
    TempoName,
}

/// Sets a text in all fields in which the crate looks for it.
pub(crate) fn set_text(song: &mut Song, which: SongText, text: &str) {
    let fields: &mut [&mut String] = match which {
        SongText::Title => &mut [&mut song.name],
        SongText::Subtitle => &mut [&mut song.subtitle],
        SongText::Artist => &mut [&mut song.artist],
        SongText::Album => &mut [&mut song.album],
        SongText::Words => &mut [&mut song.words],
        SongText::Music => &mut [&mut song.author],
        SongText::Copyright => &mut [&mut song.copyright],
        SongText::Transcriber => &mut [&mut song.transcriber, &mut song.writer],
        SongText::Instructions => &mut [&mut song.instructions, &mut song.comments],
        SongText::TempoName => &mut [&mut song.tempo_name],
    };
    for field in fields {
        text.clone_into(field);
    }
}

/// A text in the header or footer of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PageElement {
    Title,
    Subtitle,
    Artist,
    Album,
    Words,
    Music,
    WordsAndMusic,
    Copyright,
    PageNumber,
}

impl PageElement {
    pub(crate) const ALL: [Self; 9] = [
        Self::Title,
        Self::Subtitle,
        Self::Artist,
        Self::Album,
        Self::Words,
        Self::Music,
        Self::WordsAndMusic,
        Self::Copyright,
        Self::PageNumber,
    ];

    fn flag(self) -> u16 {
        match self {
            Self::Title => HEADER_FOOTER_TITLE,
            Self::Subtitle => HEADER_FOOTER_SUBTITLE,
            Self::Artist => HEADER_FOOTER_ARTIST,
            Self::Album => HEADER_FOOTER_ALBUM,
            Self::Words => HEADER_FOOTER_WORDS,
            Self::Music => HEADER_FOOTER_MUSIC,
            Self::WordsAndMusic => HEADER_FOOTER_WORD_AND_MUSIC,
            Self::Copyright => HEADER_FOOTER_COPYRIGHT,
            Self::PageNumber => HEADER_FOOTER_PAGE_NUMBER,
        }
    }

    pub(crate) fn text(self, setup: &mut PageSetup) -> &mut String {
        match self {
            Self::Title => &mut setup.title,
            Self::Subtitle => &mut setup.subtitle,
            Self::Artist => &mut setup.artist,
            Self::Album => &mut setup.album,
            Self::Words => &mut setup.words,
            Self::Music => &mut setup.music,
            Self::WordsAndMusic => &mut setup.word_and_music,
            Self::Copyright => &mut setup.copyright,
            Self::PageNumber => &mut setup.page_number,
        }
    }

    pub(crate) fn is_shown(self, setup: &PageSetup) -> bool {
        setup.header_and_footer & self.flag() != 0
    }

    pub(crate) fn show(self, setup: &mut PageSetup, shown: bool) {
        if shown {
            setup.header_and_footer |= self.flag();
        } else {
            setup.header_and_footer &= !self.flag();
        }
    }
}
