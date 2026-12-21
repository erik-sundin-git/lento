// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento info` (SPEC-CLI-011).

use std::path::Path;

use serde::Serialize;

use crate::exit::CliError;
use crate::sess::SessionCtx;

#[derive(Debug, Serialize)]
pub struct Info {
    pub schema: u32,
    pub file: String,
    pub duration_s: Option<f64>,
    pub container: String,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// Not reported by the decoder yet.
    pub bit_depth: Option<u32>,
    pub tags: Tags,
    pub session: Session,
    /// The cached song analysis, when there is one (`lento analyze` or the player made it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analysis: Option<Detected>,
}

/// Tempo and key of a cached analysis (M7-08); `null` where nothing was detected.
#[derive(Debug, Serialize)]
pub struct Detected {
    pub bpm: Option<f64>,
    pub key: Option<String>,
}

/// Reads the analysis cache; never runs an analysis.
fn detected(path: &Path) -> Option<Detected> {
    let root = lento_control::analysis::default_cache()?;
    let a = lento_control::analysis::cached(&root, &lento_session::fast_id(path).ok()?)?;
    Some(Detected {
        bpm: a.tempo.map(|t| t.bpm),
        key: a.key.map(|k| k.name()),
    })
}

#[derive(Debug, Serialize)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Session {
    /// "none" or "stored"
    pub status: &'static str,
    pub loops: u32,
    pub markers: u32,
}

/// `session`: the stored session of the file, if any (SPEC-CLI-011 AC1).
pub fn read(path: &Path, session: Option<&SessionCtx>) -> Result<Info, CliError> {
    let i = lento_engine::probe(path)?;
    Ok(Info {
        schema: 1,
        file: path.display().to_string(),
        duration_s: i.duration_secs(),
        container: i.container.clone(),
        codec: i.codec.clone(),
        sample_rate: i.sample_rate,
        channels: i.channels,
        bit_depth: None,
        tags: Tags {
            title: i.title.clone(),
            artist: i.artist.clone(),
            album: i.album.clone(),
        },
        analysis: detected(path),
        session: match session.filter(|c| c.existed) {
            Some(c) => Session {
                status: "stored",
                loops: c.session.loops.len() as u32,
                markers: c.session.markers.len() as u32,
            },
            None => Session {
                status: "none",
                loops: 0,
                markers: 0,
            },
        },
    })
}

pub fn render_text(i: &Info) -> String {
    let dur = i
        .duration_s
        .map_or("unknown".into(), |d| format!("{d:.3} s"));
    let tag = |t: &Option<String>| t.clone().unwrap_or_else(|| "-".into());
    let session = if i.session.status == "none" {
        "none".to_string()
    } else {
        format!(
            "stored ({} loops, {} markers)",
            i.session.loops, i.session.markers
        )
    };
    let detected = i.analysis.as_ref().map_or_else(String::new, |d| {
        let row =
            |id: &str, v: String| format!("{:<12} {v}\n", format!("{}:", crate::i18n::tr(id)));
        let none = tr!("cli-analyze-none");
        row(
            "cli-info-bpm",
            d.bpm.map_or(none.clone(), |b| format!("{b:.1}")),
        ) + &row("cli-info-key", d.key.clone().unwrap_or(none))
    });
    format!(
        "File:        {}\nDuration:    {dur}\nFormat:      {} / {}\nSample rate: {} Hz\nChannels:    {}\nBit depth:   {}\nTitle:       {}\nArtist:      {}\nAlbum:       {}\nSession:     {session}\n{detected}",
        i.file,
        i.container,
        i.codec,
        i.sample_rate,
        i.channels,
        i.bit_depth.map_or("unknown".into(), |b| b.to_string()),
        tag(&i.tags.title),
        tag(&i.tags.artist),
        tag(&i.tags.album),
    )
}
