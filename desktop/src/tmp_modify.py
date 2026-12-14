import re
def sub(path, old, new, count=1):
    s = open(path).read()
    assert old in s, (path, old[:60])
    s = s.replace(old, new, count)
    open(path, 'w').write(s)

# 1. InternalConfig: private in core's server module; the type lives in `internal`.
sub('app.rs', "use localsend::http::server::{self, InternalConfig, ServerConfigV2, TlsConfig};",
              "use localsend::http::server::internal::InternalConfig;\nuse localsend::http::server::{self, ServerConfigV2, TlsConfig};")

# 2. AnimationExt provides with_animation, and it wraps the SVG, not the Div.
sub('receive.rs', "use crate::widgets::{self, Theme};",
                  "use crate::widgets::{self, Theme};\nuse gpui::AnimationExt;")
sub('receive.rs', """    div()
        .size(px(200.))
        .child(gpui::svg().data(logo::LOGO_BYTES))
        .with_animation(""", """    div().size(px(200.)).child(
        gpui::svg().data(logo::LOGO_BYTES).with_animation(""")
