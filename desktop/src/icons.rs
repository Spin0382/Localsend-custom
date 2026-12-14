//! Glyphs from the Material Icons font, by name. The font ships in `assets/material-icons`.

pub const SYNC: char = '\u{e627}';
pub const WIFI_FIND: char = '\u{e7ba}';
pub const HISTORY: char = '\u{e889}';
pub const INFO_OUTLINE: char = '\u{e88f}';
pub const INSERT_DRIVE_FILE: char = '\u{e24d}';
pub const FOLDER: char = '\u{e2c7}';
pub const NOTES: char = '\u{e26c}';
pub const CONTENT_PASTE: char = '\u{e14f}';
pub const CLOSE: char = '\u{e5cd}';
pub const ADD: char = '\u{e145}';
pub const SETTINGS: char = '\u{e8b8}';
pub const ARROW_BACK: char = '\u{e5c4}';
pub const SEND: char = '\u{e163}';
pub const FOLDER_OFF: char = '\u{e2c8}';
pub const DELETE: char = '\u{e872}';
pub const EDIT: char = '\u{e3c9}';
pub const DESCRIPTIONS: char = '\u{e873}';
pub const MORE_VERT: char = '\u{e5d4}';
pub const HELP_OUTLINE: char = '\u{e8fd}';
pub const ERROR_OUTLINE: char = '\u{e001}';
pub const CHECK: char = '\u{e5ca}';
pub const CLEAR: char = '\u{e14c}';
pub const DOWNLOAD: char = '\u{e171}';
pub const STOP: char = '\u{e047}';
pub const LIST: char = '\u{e896}';
pub const INSERT_LINK: char = '\u{e250}';
pub const REFRESH: char = '\u{e5d5}';
pub const STAR: char = '\u{e838}';
pub const IMAGE: char = '\u{e3f4}';
pub const MOVIE: char = '\u{e02c}';
pub const AUDIOTRACK: char = '\u{e3a1}';
pub const TEXT_SNIPPET: char = '\u{e14d}';
pub const DARK_MODE: char = '\u{e51c}';
pub const LIGHT_MODE: char = '\u{e518}';
pub const LANGUAGE: char = '\u{e894}';
pub const FAVORITE: char = '\u{e87e}';
pub const LAUNCH: char = '\u{e895}';

/// The icon for a file, picked from its mime type like the Flutter `FileThumbnail`.
pub fn file_icon(mime: Option<&str>) -> char {
    let mime = mime.unwrap_or_default();
    if mime.starts_with("image/") {
        IMAGE
    } else if mime.starts_with("video/") {
        MOVIE
    } else if mime.starts_with("audio/") {
        AUDIOTRACK
    } else if mime.starts_with("text/") {
        TEXT_SNIPPET
    } else {
        INSERT_DRIVE_FILE
    }
}
