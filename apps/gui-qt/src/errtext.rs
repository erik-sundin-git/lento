// SPDX-License-Identifier: GPL-3.0-or-later
//! Translated text for errors and warnings that other crates report as typed values or English
//! strings (ADR 0010; the same mapping as the egui window's `errtext`, Q11). Known variants map
//! to Fluent ids here, in the GUI, in the current locale (`lento_control::i18n::set_current`);
//! anything else keeps the English text of its `Display`.

use lento_control::ExportFmt;
use lento_control::i18n::{now, now_args};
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
    id.map_or_else(|| fallback.to_owned(), now)
}

/// "invalid speed `x`: expected ...", translated.
pub fn parse_error(e: &ParseError) -> String {
    now_args(
        "err-invalid",
        &[
            ("what", known(what_id(e.what), e.what)),
            ("input", e.input.clone()),
            ("reason", known(reason_id(e.reason), e.reason)),
        ],
    )
}

/// "speed 500% is out of range; using 400%", translated.
pub fn range_warning(w: &RangeWarning) -> String {
    now_args(
        "err-out-of-range",
        &[
            ("what", known(what_id(w.what), w.what)),
            ("requested", w.requested.clone()),
            ("used", w.used.clone()),
        ],
    )
}

/// The text of an export format.
pub fn export_fmt(f: ExportFmt) -> String {
    now(match f {
        ExportFmt::Wav16 => "export-fmt-wav16",
        ExportFmt::Wav24 => "export-fmt-wav24",
        ExportFmt::Wav32f => "export-fmt-wav32f",
        ExportFmt::Flac16 => "export-fmt-flac16",
        ExportFmt::Flac24 => "export-fmt-flac24",
        ExportFmt::Ogg => "export-fmt-ogg",
        ExportFmt::Opus => "export-fmt-opus",
        ExportFmt::Mp3 => "export-fmt-mp3",
    })
}

/// A bad file-name template; other render errors keep their English text.
pub fn render_error(e: &RenderError) -> String {
    match e {
        RenderError::Template(d) => now_args("err-bad-template", &[("detail", d.to_string())]),
        other => other.to_string(),
    }
}

/// The text of a failed background export (`Update::Failed(String)`): known texts are
/// translated, anything else keeps its English wording.
pub fn export_failure(text: &str) -> String {
    match text {
        "the export thread stopped" => now("err-export-thread-stopped"),
        other => other.to_owned(),
    }
}

/// An engine warning for the status line.
pub fn engine_warning(w: &EngineWarning) -> String {
    match w {
        EngineWarning::Clamped(r) => range_warning(r),
        EngineWarning::Rejected { command, state } => now_args(
            "warn-rejected",
            &[
                ("command", (*command).to_owned()),
                ("state", format!("{state:?}")),
            ],
        ),
        EngineWarning::LoadFailed(e) => now_args("warn-load-failed", &[("error", e.to_string())]),
        EngineWarning::Truncated { at, error } => now_args(
            "warn-truncated",
            &[
                ("at", format!("{:.1}", at.secs())),
                ("error", error.to_string()),
            ],
        ),
        other => format!("{other:?}"),
    }
}
