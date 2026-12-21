// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento analyze FILE` (M7-09): tempo, downbeat and key of a song, as text or (`--json`) JSON.
//! Uses the analysis cache of `lento_control::analysis`, so a second run is instant.

use std::sync::atomic::Ordering;
use std::time::Duration;

use lento_control::analysis::{self as an, Opened};
use serde_json::json;

use crate::args::{AnalyzeArgs, Global};
use crate::exit::{CliError, Exit};
use crate::signal::INTERRUPTED;
use crate::stems_cmd;

pub fn run(g: &Global, a: &AnalyzeArgs) -> Result<Exit, CliError> {
    let id = stems_cmd::fast_id(&a.file)?;
    crate::signal::install();
    let cache = an::default_cache();
    let found = match cache.as_deref().and_then(|c| an::cached(c, &id)) {
        Some(x) => x,
        None => {
            let pcm = stems_cmd::decode(&a.file)?;
            match an::open(cache.as_deref(), &id, pcm) {
                Opened::Cached(x) => *x,
                Opened::Running(job) => {
                    while !job.is_finished() {
                        if INTERRUPTED.load(Ordering::Relaxed) {
                            job.cancel();
                            return Err(CliError::Render(lento_render::RenderError::Cancelled));
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let (x, warn) = job
                        .finish()
                        .map_err(|e| CliError::Other(tr!("cli-analyze-failed", "e" => e)))?;
                    if let (Some(w), 0) = (warn, g.quiet) {
                        eprintln!(
                            "{}",
                            tr!("cli-warning", "w" => tr!("cli-analyze-cache-warning", "e" => w))
                        );
                    }
                    x
                }
            }
        }
    };
    let file = a.file.display().to_string();
    let text = if g.json {
        let doc = json!({
            "schema": 1,
            "file": file,
            "bpm": found.tempo.map(|t| t.bpm),
            "bpm_confidence": found.tempo.map(|t| t.confidence),
            "beats_per_bar": found.tempo.map(|_| found.beats_per_bar),
            "downbeat_s": found.tempo.and(found.downbeat_s.or(found.tempo.map(|t| t.first_beat_s))),
            "key": found.key.map(|k| json!({
                "name": k.name(),
                "tonic": k.tonic,
                "mode": if k.name().ends_with("minor") { "minor" } else { "major" },
                "confidence": k.confidence,
            })),
        });
        serde_json::to_string_pretty(&doc).map_err(|e| CliError::Other(e.to_string()))? + "\n"
    } else {
        let none = tr!("cli-analyze-none");
        let conf = |c: f32| tr!("cli-analyze-confidence", "c" => format!("{c:.2}"));
        let (bpm, bar, down) = match found.tempo {
            Some(t) => (
                format!("{:.1} ({})", t.bpm, conf(t.confidence)),
                found.beats_per_bar.to_string(),
                format!("{:.3} s", found.downbeat_s.unwrap_or(t.first_beat_s)),
            ),
            None => (none.clone(), none.clone(), none.clone()),
        };
        let key = found
            .key
            .map_or(none, |k| format!("{} ({})", k.name(), conf(k.confidence)));
        row_all(&[
            ("cli-analyze-file", file),
            ("cli-analyze-bpm", bpm),
            ("cli-analyze-bar", bar),
            ("cli-analyze-downbeat", down),
            ("cli-analyze-key", key),
        ])
    };
    crate::write_stdout(&text)?;
    Ok(Exit::Success)
}

fn row_all(rows: &[(&str, String)]) -> String {
    rows.iter()
        .map(|(id, v)| format!("{:<15}{v}\n", format!("{}:", crate::i18n::tr(id))))
        .collect()
}
