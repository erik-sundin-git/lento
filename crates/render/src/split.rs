// SPDX-License-Identifier: GPL-3.0-or-later
//! Split by markers (SPEC-EXP-023): one file per marker region.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use lento_types::Time;

use crate::{
    ExportJob, Exported, NameFields, Progress, RenderError, Settings, expand_name, export,
};

/// Audio before the first marker is a region of its own only if longer than this.
pub const MIN_LEAD_SECS: f64 = 1.0;
/// `{marker}` of the region before the first marker.
pub const LEAD_LABEL: &str = "start";

/// A marker: a label at a time of the original song.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub label: String,
    pub time: Time,
}

/// One output file: `[from, to)` of the song. `label` is the `{marker}` value.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitRegion {
    pub label: String,
    pub from: Time,
    pub to: Time,
}

/// Marker i to marker i+1; the last region runs to `duration`. Audio before the first marker
/// is a region (labelled [`LEAD_LABEL`]) only if over [`MIN_LEAD_SECS`]. Markers are sorted by
/// time; those at or past the end, and regions without length, are dropped.
pub fn split_regions(markers: &[Marker], duration: Time) -> Vec<SplitRegion> {
    let end = duration.secs();
    let mut m: Vec<&Marker> = markers
        .iter()
        .filter(|m| m.time.secs() >= 0.0 && m.time.secs() < end)
        .collect();
    m.sort_by(|a, b| a.time.secs().total_cmp(&b.time.secs()));
    let mut out = Vec::new();
    if let Some(first) = m.first()
        && first.time.secs() > MIN_LEAD_SECS
    {
        out.push(SplitRegion {
            label: LEAD_LABEL.into(),
            from: Time::from_secs(0.0),
            to: first.time,
        });
    }
    for (i, mk) in m.iter().enumerate() {
        let to = m.get(i + 1).map_or(duration, |n| n.time);
        if to.secs() > mk.time.secs() {
            out.push(SplitRegion {
                label: mk.label.clone(),
                from: mk.time,
                to,
            });
        }
    }
    out
}

/// File names for `regions` from `template`, numbered `n` = 1.., with `{marker}` the label.
/// Equal names (ignoring case) get `-2`, `-3` ... before the extension, so no region overwrites another.
pub fn split_names(
    regions: &[SplitRegion],
    template: &str,
    stem: &str,
    ext: &str,
    settings: &Settings,
) -> Result<Vec<String>, RenderError> {
    let mut names: Vec<String> = Vec::new();
    for (i, r) in regions.iter().enumerate() {
        let mut f = NameFields::for_settings(stem, ext, settings, i + 1);
        f.marker = Some(r.label.clone());
        let base = expand_name(template, &f)?;
        let mut name = base.clone();
        let mut k = 2;
        while names
            .iter()
            .any(|n| n.to_lowercase() == name.to_lowercase())
        {
            name = match base.rsplit_once('.') {
                Some((s, e)) => format!("{s}-{k}.{e}"),
                None => format!("{base}-{k}"),
            };
            k += 1;
        }
        names.push(name);
    }
    Ok(names)
}

/// Where and under which names the regions go.
#[derive(Clone, Copy, Debug)]
pub struct SplitOutput<'a> {
    /// Name template (`{marker}`, `{n}`, `{stem}`, ...).
    pub template: &'a str,
    /// `{stem}`: the input file's name without extension.
    pub stem: &'a str,
    pub dir: &'a Path,
}

/// Export every region of `markers` into `out_dir` (`job.output` and `job.settings.range` are
/// replaced per region; a loop export is turned off). Stops at the first error and removes
/// nothing already written. Progress is per file: `done/total` restarts for each region.
pub fn export_split(
    job: &ExportJob,
    markers: &[Marker],
    duration: Time,
    out: SplitOutput,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, Progress),
) -> Result<Vec<Exported>, RenderError> {
    let regions = split_regions(markers, duration);
    if regions.is_empty() {
        return Err(RenderError::EmptyRange);
    }
    let ext = job.format.extension();
    let names = split_names(&regions, out.template, out.stem, ext, &job.settings)?;
    if !job.overwrite
        && let Some(p) = names.iter().map(|n| out.dir.join(n)).find(|p| p.exists())
    {
        return Err(RenderError::Exists(p));
    }
    let mut done = Vec::new();
    for (i, (r, name)) in regions.iter().zip(&names).enumerate() {
        let path = out.dir.join(name);
        let one = ExportJob {
            pcm: job.pcm,
            input_path: job.input_path,
            output: &path,
            settings: Settings {
                range: Some((r.from, Some(r.to))),
                loop_export: None,
                ..job.settings
            },
            format: job.format,
            dither: job.dither,
            tags: job.tags.clone(),
            overwrite: job.overwrite,
        };
        done.push(export(&one, cancel, &mut |p| progress(i, p))?);
    }
    Ok(done)
}
