//! The LocalSend logo, so GPUI can rotate it natively
//! (`with_timed_transformation` only exists on SVG elements).
//!
//! `assets/logo.svg` is a vector trace of `app/assets/img/logo-512.png` (the asset
//! the Flutter UI draws), diffed against the bitmap at 99.5% pixel equality.
//! `#PRIMARY` marks the single fill color; the UI substitutes the theme primary.

const LOGO: &str = include_str!("../assets/logo.svg");

/// The logo SVG, tinted with `color` (e.g. `#006a60`).
pub fn logo_svg(color: &str) -> String {
    LOGO.replace("#PRIMARY", color)
}
