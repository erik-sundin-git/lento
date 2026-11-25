// SPDX-License-Identifier: GPL-3.0-or-later
//! Output name templates (SPEC-EXP-031 AC1).

use lento_types::{Pitch, Speed};

use crate::RenderError;

pub const DEFAULT_TEMPLATE: &str = "{stem}-{speed}.{ext}";

/// Values for the template fields. `ext` is the OUTPUT extension, without the dot.
#[derive(Clone, Debug)]
pub struct NameFields {
    pub stem: String,
    pub ext: String,
    pub speed: Speed,
    pub pitch: Pitch,
    pub marker: Option<String>,
    pub loop_name: Option<String>,
    pub n: usize,
}

impl NameFields {
    /// Fields for a render: `{speed}`/`{pitch}` show 100 % / 0 under bypass.
    pub fn for_settings(stem: &str, ext: &str, s: &crate::Settings, n: usize) -> Self {
        NameFields {
            stem: stem.into(),
            ext: ext.into(),
            speed: s.effective_speed(),
            pitch: s.effective_pitch(),
            marker: None,
            loop_name: None,
            n,
        }
    }
}

/// Expand `{stem} {ext} {speed} {pitch} {marker} {loop} {n}`. `{speed}` is the percent
/// (`75`, `72.5`); `{pitch}` is like `-2st+15c` and empty at 0. Path separators in field values
/// become `_`, so the result is a single file name.
pub fn expand_name(template: &str, f: &NameFields) -> Result<String, RenderError> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let end = rest[i..]
            .find('}')
            .ok_or_else(|| RenderError::Template("unclosed {".into()))?;
        let key = &rest[i + 1..i + end];
        let v = match key {
            "stem" => f.stem.clone(),
            "ext" => f.ext.clone(),
            "speed" => format!("{:.1}", f.speed.percent())
                .trim_end_matches(".0")
                .to_string(),
            "pitch" => pitch_text(f.pitch),
            "marker" => f.marker.clone().unwrap_or_default(),
            "loop" => f.loop_name.clone().unwrap_or_default(),
            "n" => f.n.to_string(),
            other => return Err(RenderError::Template(format!("unknown field {{{other}}}"))),
        };
        out.push_str(&sanitize(&v));
        rest = &rest[i + end + 1..];
    }
    out.push_str(rest);
    if matches!(out.as_str(), "" | "." | "..") {
        return Err(RenderError::Template(format!(
            "expands to an unusable name {out:?}"
        )));
    }
    Ok(out)
}

/// Characters that are not safe in a file name on some platform (`/ \\ : * ? " < > |`) and
/// control characters become `_`.
fn sanitize(v: &str) -> String {
    v.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn pitch_text(p: Pitch) -> String {
    let mut s = String::new();
    if p.semitones() != 0 {
        s += &format!("{:+}st", p.semitones());
    }
    if p.cents() != 0 {
        s += &format!("{:+}c", p.cents());
    }
    s
}
