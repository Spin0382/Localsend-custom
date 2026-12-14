//! Glyphs from the Material Icons font, by name. The font ships in `assets/material-icons`.
//! Codepoints regenerated from that font's cmap, so they always match the shipped font.

pub const SYNC: char = '\u{e62f}';
pub const WIFI_FIND: char = '\u{f05a8}';
pub const HISTORY: char = '\u{e314}';
pub const INFO_OUTLINE: char = '\u{e33d}';
pub const INSERT_DRIVE_FILE: char = '\u{e342}';
pub const FOLDER: char = '\u{e2a3}';
pub const NOTES: char = '\u{e44c}';
pub const CONTENT_PASTE: char = '\u{e192}';
pub const CLOSE: char = '\u{e16a}';
pub const ADD: char = '\u{e047}';
pub const SETTINGS: char = '\u{e57f}';
pub const ARROW_BACK: char = '\u{e092}';
pub const SEND: char = '\u{e571}';
pub const FOLDER_OFF: char = '\u{f0508}';
pub const DELETE: char = '\u{e1b9}';
pub const EDIT: char = '\u{e21a}';
pub const DESCRIPTIONS: char = '\u{e1bf}';
pub const MORE_VERT: char = '\u{e404}';
pub const HELP_OUTLINE: char = '\u{e30b}';
pub const ERROR_OUTLINE: char = '\u{e238}';
pub const CHECK: char = '\u{e156}';
pub const CLEAR: char = '\u{e168}';
pub const DOWNLOAD: char = '\u{e201}';
pub const STOP: char = '\u{e606}';
pub const LIST: char = '\u{e384}';
pub const INSERT_LINK: char = '\u{e345}';
pub const REFRESH: char = '\u{e514}';
pub const STAR: char = '\u{e5f9}';
pub const IMAGE: char = '\u{e332}';
pub const MOVIE: char = '\u{e40d}';
pub const AUDIOTRACK: char = '\u{e0b6}';
pub const TEXT_SNIPPET: char = '\u{e651}';
pub const DARK_MODE: char = '\u{e1b0}';
pub const LIGHT_MODE: char = '\u{e37a}';
pub const LANGUAGE: char = '\u{e366}';
pub const FAVORITE: char = '\u{e25b}';
pub const LAUNCH: char = '\u{e36c}';

pub const OPEN_IN_NEW: char = '\u{e45c}';
pub const LOCK: char = '\u{e3ae}';
pub const LOCK_OPEN: char = '\u{e3b0}';
pub const CHECK_CIRCLE: char = '\u{e159}';
pub const RADIO_BUTTON_UNCHECKED: char = '\u{e504}';
pub const CONTENT_COPY: char = '\u{e190}';
pub const BLOCK: char = '\u{e0e1}';
pub const WIFI: char = '\u{e6e7}';

pub const LINK: char = '\u{e380}';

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
/// The icon alphabet of Flutter's `fingerprintToIcons`, in order.
pub const FINGERPRINT_ALPHABET: [char; 260] = [
    '\u{e037}',
    '\u{e03c}',
    '\u{e063}',
    '\u{e072}',
    '\u{e076}',
    '\u{e084}',
    '\u{e085}',
    '\u{e089}',
    '\u{f04be}',
    '\u{e090}',
    '\u{e0b1}',
    '\u{e0b2}',
    '\u{e0b6}',
    '\u{f04c5}',
    '\u{e0c4}',
    '\u{e0c8}',
    '\u{e0c9}',
    '\u{f04c6}',
    '\u{e0cf}',
    '\u{e0d2}',
    '\u{e0dd}',
    '\u{e0df}',
    '\u{e0e0}',
    '\u{e0e4}',
    '\u{e0ee}',
    '\u{e0f1}',
    '\u{e113}',
    '\u{e115}',
    '\u{e116}',
    '\u{e11e}',
    '\u{e120}',
    '\u{e121}',
    '\u{e122}',
    '\u{e138}',
    '\u{e143}',
    '\u{e144}',
    '\u{f04cb}',
    '\u{e149}',
    '\u{f04cc}',
    '\u{e14d}',
    '\u{e151}',
    '\u{e153}',
    '\u{e15d}',
    '\u{f04cd}',
    '\u{e163}',
    '\u{e16f}',
    '\u{e179}',
    '\u{e17d}',
    '\u{e185}',
    '\u{e186}',
    '\u{e191}',
    '\u{f0858}',
    '\u{f04d9}',
    '\u{e199}',
    '\u{e19b}',
    '\u{e19f}',
    '\u{f04da}',
    '\u{f0797}',
    '\u{e1b9}',
    '\u{f04ed}',
    '\u{e1d2}',
    '\u{e1d3}',
    '\u{e1d5}',
    '\u{e1d7}',
    '\u{e1fc}',
    '\u{e214}',
    '\u{e217}',
    '\u{e21a}',
    '\u{f04f8}',
    '\u{e229}',
    '\u{e22a}',
    '\u{e22c}',
    '\u{e22f}',
    '\u{e234}',
    '\u{e248}',
    '\u{e250}',
    '\u{e252}',
    '\u{f04fd}',
    '\u{e25a}',
    '\u{e25b}',
    '\u{e262}',
    '\u{e263}',
    '\u{e287}',
    '\u{e288}',
    '\u{e28a}',
    '\u{e28d}',
    '\u{e28e}',
    '\u{e295}',
    '\u{e297}',
    '\u{e2a0}',
    '\u{f0866}',
    '\u{e2bb}',
    '\u{e2d3}',
    '\u{e2e4}',
    '\u{e2ee}',
    '\u{f06be}',
    '\u{e2f3}',
    '\u{e2ff}',
    '\u{e304}',
    '\u{e306}',
    '\u{f0517}',
    '\u{e315}',
    '\u{f0518}',
    '\u{e318}',
    '\u{e325}',
    '\u{e32a}',
    '\u{f051d}',
    '\u{e330}',
    '\u{e331}',
    '\u{e34a}',
    '\u{e34e}',
    '\u{f052a}',
    '\u{f052b}',
    '\u{e351}',
    '\u{e35d}',
    '\u{e35e}',
    '\u{e365}',
    '\u{e36d}',
    '\u{e379}',
    '\u{e37b}',
    '\u{e380}',
    '\u{e383}',
    '\u{e38c}',
    '\u{e38d}',
    '\u{e391}',
    '\u{e393}',
    '\u{e394}',
    '\u{e398}',
    '\u{e39a}',
    '\u{e3a0}',
    '\u{e3a6}',
    '\u{e3a7}',
    '\u{e3a8}',
    '\u{e3ae}',
    '\u{e3c1}',
    '\u{e3c8}',
    '\u{e3d2}',
    '\u{e3d3}',
    '\u{e3d9}',
    '\u{e3db}',
    '\u{e3dc}',
    '\u{e3dd}',
    '\u{e3e1}',
    '\u{e3e6}',
    '\u{e3e7}',
    '\u{f053d}',
    '\u{e3fe}',
    '\u{f053e}',
    '\u{e40a}',
    '\u{e40b}',
    '\u{e40d}',
    '\u{e414}',
    '\u{f0541}',
    '\u{e42e}',
    '\u{e44f}',
    '\u{f07b7}',
    '\u{e463}',
    '\u{e465}',
    '\u{e46b}',
    '\u{e478}',
    '\u{f0546}',
    '\u{e491}',
    '\u{e4a1}',
    '\u{f0548}',
    '\u{e4a2}',
    '\u{e4b6}',
    '\u{e4be}',
    '\u{e4c3}',
    '\u{e4c9}',
    '\u{e4dc}',
    '\u{e4e0}',
    '\u{e4e4}',
    '\u{e4ea}',
    '\u{f07ba}',
    '\u{e4ef}',
    '\u{e4f0}',
    '\u{e4f4}',
    '\u{e4f5}',
    '\u{e501}',
    '\u{e502}',
    '\u{e506}',
    '\u{e50c}',
    '\u{f055a}',
    '\u{e511}',
    '\u{e514}',
    '\u{e532}',
    '\u{f055c}',
    '\u{e53d}',
    '\u{f0561}',
    '\u{e542}',
    '\u{e54d}',
    '\u{f0562}',
    '\u{e553}',
    '\u{e559}',
    '\u{e55a}',
    '\u{e567}',
    '\u{e57f}',
    '\u{f0877}',
    '\u{e596}',
    '\u{e59b}',
    '\u{e59c}',
    '\u{e5a0}',
    '\u{f0569}',
    '\u{e5b7}',
    '\u{e5c5}',
    '\u{e5c6}',
    '\u{e5c8}',
    '\u{e5d0}',
    '\u{f07c6}',
    '\u{e5db}',
    '\u{e5e8}',
    '\u{e5e9}',
    '\u{e5ea}',
    '\u{e5ec}',
    '\u{e5ef}',
    '\u{e5f2}',
    '\u{e5f3}',
    '\u{f0570}',
    '\u{f0572}',
    '\u{e5f8}',
    '\u{e5f9}',
    '\u{e60a}',
    '\u{e60e}',
    '\u{e612}',
    '\u{f0585}',
    '\u{e640}',
    '\u{f0587}',
    '\u{e654}',
    '\u{e655}',
    '\u{e656}',
    '\u{e65b}',
    '\u{e66c}',
    '\u{e66d}',
    '\u{f07cc}',
    '\u{e672}',
    '\u{e674}',
    '\u{e675}',
    '\u{e683}',
    '\u{e68a}',
    '\u{e697}',
    '\u{f0597}',
    '\u{e6a8}',
    '\u{e6b4}',
    '\u{e6bd}',
    '\u{e6c1}',
    '\u{f07d3}',
    '\u{f07d4}',
    '\u{f05a0}',
    '\u{e6cb}',
    '\u{e6ce}',
    '\u{f05a2}',
    '\u{e6d3}',
    '\u{e6d9}',
    '\u{e6e1}',
    '\u{e6e3}',
    '\u{e6e7}',
    '\u{f07da}',
    '\u{e6f0}',
    '\u{e6f1}',
    '\u{e6f2}',
];
