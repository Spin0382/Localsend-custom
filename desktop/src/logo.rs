//! The LocalSend logo as raw SVG bytes, embedded so GPUI can rotate it without
//! a runtime asset lookup. `assets/logo.svg` is a vector trace of the Flutter
//! app's `logo-512.png` (99.5% pixel match); `#PRIMARY` is its single fill hook.

pub const LOGO_BYTES: &[u8] = include_bytes!("../assets/logo.svg");
