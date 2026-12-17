// SPDX-License-Identifier: GPL-3.0-or-later
//! Translated text for errors and warnings that other crates report as typed values or
//! English strings (ADR 0010, M6-07c). Known variants map to ids here, in the GUI; anything
//! else keeps the English text of its `Display`.

use lento_engine::EngineWarning;
use lento_render::RenderError;
use lento_types::{ParseError, RangeWarning};

/// The id of a known `ParseError::what`.
fn what_id(what: &str) -> Option<&'static str> {
    Some(match what {
        "speed" => "err-what-speed",
        "pitch" => "err-what-pitch",
        "quality" => "err-what-quality",
        "name" => "err-what-name",
        "time" => "err-what-time",
        _ => return None,
    })
}

/// The id of a known `ParseError::reason`.
fn reason_id(reason: &str) -> Option<&'static str> {
    Some(match reason {
        "expected a number" => "err-reason-expected-a-number",
        "expected e.g. -2st+15c, -1.85 or +50c" => "err-reason-pitch-format",
        "a number without `st` or `c` must stand alone" => "err-reason-pitch-alone",
        "expected best or fast" => "err-reason-quality",
        "must not be empty or start or end with a space" => "err-reason-name-empty",
        "must not be a number (`@3` means marker 3)" => "err-reason-name-number",
        "must not end in an offset such as `-2` or `+0.5`" => "err-reason-name-offset",
        "must not end in `+` or `-`" => "err-reason-name-sign",
        "expected a name or marker number after `@`" => "err-reason-time-at",
        "expected an offset after `+` or `-`" => "err-reason-time-offset",
        "expected seconds, m:ss.fff, h:mm:ss.fff, start, end or @name" => "err-reason-time",
        "expected e.g. 75%, 0.75 or 0.75x" => "err-reason-speed",
        _ => return None,
    })
}

fn known(id: Option<&'static str>, fallback: &str) -> String {
    id.map_or_else(|| fallback.to_owned(), crate::i18n::tr)
}

/// "invalid speed `x`: expected ...", translated.
pub fn parse_error(e: &ParseError) -> String {
    tr!(
        "err-invalid",
        "what" => known(what_id(e.what), e.what),
        "input" => &e.input,
        "reason" => known(reason_id(e.reason), e.reason),
    )
}

/// "speed 500% is out of range; using 400%", translated.
pub fn range_warning(w: &RangeWarning) -> String {
    tr!(
        "err-out-of-range",
        "what" => known(what_id(w.what), w.what),
        "requested" => &w.requested,
        "used" => &w.used,
    )
}

/// A stem's display name; names the models do not know (and user presets) stay as they are.
pub fn stem_name(name: &str) -> String {
    match name {
        "vocals" => tr!("stem-vocals"),
        "drums" => tr!("stem-drums"),
        "bass" => tr!("stem-bass"),
        "other" => tr!("stem-other"),
        _ => name.to_owned(),
    }
}

/// A built-in stem preset's display name.
pub fn stem_preset(name: &str) -> String {
    match name {
        "no bass" => tr!("stem-preset-no-bass"),
        "bass only" => tr!("stem-preset-bass-only"),
        "no drums" => tr!("stem-preset-no-drums"),
        "drums + bass" => tr!("stem-preset-drums-bass"),
        _ => name.to_owned(),
    }
}

/// The text on an export format button.
pub fn export_fmt(f: lento_control::ExportFmt) -> String {
    use lento_control::ExportFmt as F;
    match f {
        F::Wav16 => tr!("export-fmt-wav16"),
        F::Wav24 => tr!("export-fmt-wav24"),
        F::Wav32f => tr!("export-fmt-wav32f"),
        F::Flac16 => tr!("export-fmt-flac16"),
        F::Flac24 => tr!("export-fmt-flac24"),
        F::Ogg => tr!("export-fmt-ogg"),
        F::Opus => tr!("export-fmt-opus"),
        F::Mp3 => tr!("export-fmt-mp3"),
    }
}

/// A bad file-name template; other render errors keep their English text.
pub fn render_error(e: &RenderError) -> String {
    match e {
        RenderError::Template(d) => tr!("err-bad-template", "detail" => d),
        other => other.to_string(),
    }
}

/// The text of a failed background export (`Update::Failed(String)`): known texts are
/// translated, anything else keeps its English wording.
pub fn export_failure(text: &str) -> String {
    match text {
        "the export thread stopped" => tr!("err-export-thread-stopped"),
        other => other.to_owned(),
    }
}

/// An engine warning for the status line.
pub fn engine_warning(w: &EngineWarning) -> String {
    match w {
        EngineWarning::Clamped(r) => range_warning(r),
        EngineWarning::Rejected { command, state } => {
            tr!("warn-rejected", "command" => command, "state" => format!("{state:?}"))
        }
        EngineWarning::LoadFailed(e) => tr!("warn-load-failed", "error" => e),
        EngineWarning::Truncated { at, error } => {
            tr!("warn-truncated", "at" => format!("{:.1}", at.secs()), "error" => error)
        }
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn english_text_matches_the_display_of_the_error() {
        for input in ["abc", "", "-"] {
            let e = lento_types::Speed::parse(input).unwrap_err();
            assert_eq!(parse_error(&e), e.to_string());
        }
        let e = lento_types::Pitch::parse("1.5x").unwrap_err();
        assert_eq!(parse_error(&e), e.to_string());
        let w = lento_types::Speed::parse("9999").unwrap().warning.unwrap();
        assert_eq!(range_warning(&w), w.to_string());
    }

    #[test]
    fn every_known_reason_resolves() {
        for r in [
            "expected e.g. 75%, 0.75 or 0.75x",
            "must not end in `+` or `-`",
        ] {
            assert!(reason_id(r).is_some());
        }
        assert_eq!(
            known(reason_id("something new"), "something new"),
            "something new"
        );
    }
}
