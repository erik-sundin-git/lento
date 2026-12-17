// SPDX-License-Identifier: GPL-3.0-or-later
//! The Export tab of the drawer (M4-18; SPEC-GUI-014, SPEC-EXP-031, SPEC-EXP-040): format,
//! quality, range, fades, normalisation, name template and folder. The export runs on its
//! own thread (`control::ExportRun`); this file only draws, shows progress and asks before
//! replacing a file. The logic is `control::export`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use lento_control::{ExportFmt, ExportOpts, ExportScope, View};
use lento_render::background::{
    BatchJob, BatchResult, Request as ExportRequest, Running as ExportRun, Update, batch,
};

use lento_render::{Settings, StemPcm};
use lento_session::Store;

use crate::export_settings::{OptsExt, title_preview, track_settings};
use crate::theme::{MIN_CONTROL, Tokens};

/// A batch export of the playlist on its own thread (SPEC-EXP-030).
#[derive(Debug)]
struct BatchRun {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Option<BatchResult>>,
    done: usize,
    total: usize,
    failed: usize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for BatchRun {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What the tab remembers between frames.
#[derive(Debug, Default)]
pub struct ExportPanel {
    pub opts: ExportOpts,
    run: Option<ExportRun>,
    batch: Option<BatchRun>,
    /// 0..=1 while an export runs.
    progress: f64,
    /// The song is still being decoded (the bar is for the decode, not the render).
    decoding: bool,
    /// The last result, or why nothing started.
    pub status: String,
    /// A request waiting for the user's yes to replace an existing file (EXP-031 AC2).
    confirm: Option<ExportRequest>,
    /// The folder as typed; empty means next to the song.
    folder: String,
    /// The Browse dialog is open on a helper thread (it blocks until it closes).
    browse: Option<Receiver<crate::dialog::Picked>>,
    /// The folder is read-only: the save dialog is open for this request.
    ask: Option<(Receiver<crate::dialog::Picked>, ExportRequest)>,
    /// The batch folder is read-only: the folder dialog is open for this batch.
    batch_ask: Option<BatchAsk>,
}

/// A batch waiting for the user to pick a writable folder.
#[derive(Debug)]
struct BatchAsk {
    rx: Receiver<crate::dialog::Picked>,
    /// The folder that was not writable (the message if the user cancels).
    refused: PathBuf,
    o: ExportOpts,
    settings: Settings,
    tracks: Vec<PathBuf>,
    store: Option<Store>,
    open: Option<PathBuf>,
}

fn button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(egui::Vec2::splat(MIN_CONTROL))
}

fn choice(ui: &mut egui::Ui, on: bool, label: &str, t: &Tokens) -> bool {
    let mut b =
        egui::Button::new(egui::RichText::new(label).color(if on { t.on_accent } else { t.text }))
            .min_size(egui::Vec2::splat(MIN_CONTROL));
    if on {
        b = b.fill(t.accent);
    }
    let r = ui.add(b);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    r.clicked()
}

impl ExportPanel {
    pub fn running(&self) -> bool {
        // A pending save/folder dialog counts too: no second dialog or export meanwhile (M6-13 review).
        self.run.is_some() || self.batch.is_some() || self.ask.is_some() || self.batch_ask.is_some()
    }

    /// "Batch export playlist...": the tracks with the view's speed, pitch and EQ, whole
    /// songs, into the folder (or the first track's). The default name gets the track number
    /// so names never collide. Each track's own session (from `store`) supplies speed, pitch,
    /// EQ, channel mode and volume; the open song `open` uses the window's values (EXP-030 AC4).
    pub fn start_batch(
        &mut self,
        view: &View,
        tracks: Vec<PathBuf>,
        store: Option<Store>,
        open: Option<&Path>,
    ) {
        if self.running() || tracks.is_empty() {
            return;
        }
        let o = ExportOpts {
            scope: ExportScope::Song,
            ..self.opts.clone()
        };
        let settings = match o.settings(view) {
            Ok(s) => s,
            Err(e) => return self.status = e,
        };
        let open_live = open.map(Path::to_path_buf);
        let dir = o.dir.clone().unwrap_or_else(|| {
            tracks[0]
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default()
        });
        if crate::writable::batch_needs_folder(
            o.dir.is_some(),
            dir.is_dir(),
            crate::writable::is_writable(&dir),
        ) {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::dialog::pick_folder());
            });
            self.status = tr!("export-batch-pick-folder", "dir" => dir.display());
            self.batch_ask = Some(BatchAsk {
                rx,
                refused: dir,
                o,
                settings,
                tracks,
                store,
                open: open_live,
            });
            return;
        }
        if dir.is_dir() && !crate::writable::is_writable(&dir) {
            // A folder the user picked: one clear status for the whole batch, not an error per file.
            return self.status = tr!("export-batch-folder-read-only", "dir" => dir.display());
        }
        self.launch_batch(o, settings, tracks, store, open_live, dir);
    }

    fn launch_batch(
        &mut self,
        o: ExportOpts,
        settings: Settings,
        tracks: Vec<PathBuf>,
        store: Option<Store>,
        open_live: Option<PathBuf>,
        dir: PathBuf,
    ) {
        let template = if o.template.contains("{n}") {
            o.template.clone()
        } else {
            format!("{{n}}-{}", o.template)
        };
        let (format, total) = (o.format(), tracks.len());
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("batch-export".into())
            .spawn(move || {
                // Session reads are file I/O: they happen here, not on the UI thread.
                let per =
                    track_settings(&o, &settings, &tracks, store.as_ref(), open_live.as_deref());
                let job = BatchJob {
                    inputs: &tracks,
                    dir: &dir,
                    format,
                    template: &template,
                    settings,
                    per_input: &per,
                    jobs: 2,
                    overwrite: false,
                };
                let on_done = |_: usize, r: &BatchResult| {
                    let _ = tx.send(Some(r.clone()));
                };
                batch(&job, &c, &on_done);
                let _ = tx.send(None);
            })
            .ok();
        self.status.clear();
        self.batch = Some(BatchRun {
            cancel,
            rx,
            done: 0,
            total,
            failed: 0,
            thread,
        });
    }

    fn poll_batch(&mut self) {
        let Some(b) = self.batch.as_mut() else { return };
        let mut end = false;
        while let Ok(m) = b.rx.try_recv() {
            match m {
                Some(r) => {
                    b.done += 1;
                    b.failed += usize::from(matches!(r, BatchResult::Failed(_)));
                }
                None => end = true,
            }
        }
        // A thread that ended without its last message (it panicked) ends the batch too.
        end |= b.thread.as_ref().is_none_or(|t| t.is_finished()) && b.rx.try_recv().is_err();
        if end {
            let cancelled = b.cancel.load(Ordering::Relaxed);
            self.status = match (cancelled, b.failed) {
                (true, _) => tr!("export-batch-cancelled", "done" => b.done, "total" => b.total),
                (_, 0) => tr!("export-batch-done", "count" => b.done),
                (_, f) => tr!("export-batch-failed", "done" => b.done - f, "failed" => f),
            };
            self.batch = None;
        }
    }

    /// Takes in what the export thread reported; call once per frame.
    pub fn poll(&mut self) {
        self.poll_batch();
        if let Some(a) = &self.batch_ask
            && let Ok(r) = a.rx.try_recv()
            && let Some(a) = self.batch_ask.take()
        {
            match r {
                Ok(Some(dir)) if crate::writable::is_writable(&dir) => {
                    self.launch_batch(a.o, a.settings, a.tracks, a.store, a.open, dir);
                }
                Ok(Some(dir)) => {
                    self.status = tr!("export-batch-folder-read-only", "dir" => dir.display());
                }
                // Cancelled: the batch does not start, and says why.
                Ok(None) => {
                    self.status =
                        tr!("export-batch-folder-read-only", "dir" => a.refused.display());
                }
                Err(e) => self.status = e,
            }
        }
        if let Some(rx) = &self.browse
            && let Ok(r) = rx.try_recv()
        {
            self.browse = None;
            match r {
                Ok(Some(p)) => self.folder = p.display().to_string(),
                Ok(None) => {}
                Err(e) => self.status = e,
            }
        }
        if let Some((rx, _)) = &self.ask
            && let Ok(r) = rx.try_recv()
            && let Some((_, mut req)) = self.ask.take()
        {
            match r {
                Ok(Some(p)) => {
                    // The dialog already confirmed replacing an existing file.
                    req.out = p;
                    req.overwrite = true;
                    self.launch(req);
                }
                Ok(None) => self.status.clear(),
                Err(e) => self.status = e,
            }
        }
        let Some(run) = self.run.as_mut() else { return };
        for u in run.poll() {
            match u {
                Update::Decoding(f) => {
                    self.decoding = true;
                    self.progress = f.unwrap_or(0.0);
                }
                Update::Progress(p) => {
                    self.decoding = false;
                    self.progress = p;
                }
                Update::Done(p) => self.status = tr!("export-exported", "path" => p.display()),
                Update::Cancelled => self.status = tr!("export-cancelled"),
                Update::Failed(e) => {
                    self.status =
                        tr!("export-failed", "error" => crate::errtext::export_failure(&e));
                }
            }
        }
        if run.finished() {
            self.run = None;
        }
    }

    /// Builds the request for the song and options; `Err` says what is missing.
    pub fn request(&self, view: &View, song: Option<&Path>) -> Result<ExportRequest, String> {
        let song = song.ok_or_else(|| tr!("export-need-song"))?.to_path_buf();
        let settings = self.opts.settings(view)?;
        let out = self.opts.target(&settings, &song)?;
        Ok(ExportRequest {
            song,
            out,
            settings,
            format: self.opts.format(),
            overwrite: false,
            stems: None,
        })
    }

    /// The Export button: starts at once, or asks first when the file exists.
    ///
    /// With `stems` (the engine's shared 16-bit stems, no copy) and a mixer, the song is
    /// rendered from the stems at the session's current mix (M5-09b; SPEC-DSP-041 AC6).
    pub fn start(&mut self, view: &View, song: Option<&Path>, stems: Option<&StemPcm>) {
        if self.run.is_some() {
            return;
        }
        match self.request(view, song) {
            Err(e) => self.status = e,
            Ok(mut req) => {
                if let (Some(pcm), Some(m)) = (stems, view.aux.stems.as_ref()) {
                    req.stems = Some((pcm.clone(), m.levels(&view.session.stems)));
                }
                let dir = crate::writable::parent_dir(&req.out);
                if crate::writable::export_needs_dialog(crate::writable::is_writable(dir)) {
                    self.ask_where(req);
                } else if req.needs_confirm() {
                    self.confirm = Some(req);
                } else {
                    self.launch(req);
                }
            }
        }
    }

    /// The folder takes no new files: ask where to save, on a helper thread.
    fn ask_where(&mut self, req: ExportRequest) {
        let name = req
            .out
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::dialog::pick_save_as(&name));
        });
        self.status = tr!("export-folder-read-only");
        self.ask = Some((rx, req));
    }

    fn launch(&mut self, req: ExportRequest) {
        self.status.clear();
        self.progress = 0.0;
        self.decoding = false;
        self.confirm = None;
        self.run = Some(ExportRun::start(req));
    }

    pub fn cancel(&mut self) {
        if let Some(b) = &self.batch {
            b.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(r) = &self.run {
            r.cancel();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        song: Option<&Path>,
        stems: Option<&StemPcm>,
        t: &Tokens,
    ) {
        self.poll();
        if self.running() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        self.format_rows(ui, t);
        ui.separator();
        self.range_rows(ui, view, t);
        ui.separator();
        self.fx_rows(ui);
        ui.separator();
        self.name_rows(ui, view, song);
        ui.separator();
        self.run_rows(ui, view, song, stems);
    }

    fn format_rows(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        ui.horizontal_wrapped(|ui| {
            for f in ExportFmt::ALL {
                if f == ExportFmt::Mp3 && !lento_render::MP3_AVAILABLE {
                    continue;
                }
                if choice(ui, self.opts.fmt == f, &crate::errtext::export_fmt(f), t) {
                    self.opts.fmt = f;
                }
            }
        });
        let o = &mut self.opts;
        ui.horizontal(|ui| match o.fmt {
            ExportFmt::Ogg => {
                let l = ui.label(tr!("export-quality"));
                ui.add(egui::DragValue::new(&mut o.ogg_quality).range(0..=10))
                    .labelled_by(l.id);
            }
            ExportFmt::Opus => {
                let l = ui.label(tr!("export-bitrate"));
                ui.add(egui::DragValue::new(&mut o.opus_kbps).range(32..=256))
                    .labelled_by(l.id);
            }
            ExportFmt::Mp3 => {
                let l = ui.label(tr!("export-vbr"));
                ui.add(egui::DragValue::new(&mut o.mp3_vbr).range(0..=9))
                    .labelled_by(l.id);
            }
            _ => {
                ui.weak(tr!("export-lossless"));
            }
        });
    }

    fn range_rows(&mut self, ui: &mut egui::Ui, view: &View, t: &Tokens) {
        let has_loop = view.region.is_some();
        ui.horizontal_wrapped(|ui| {
            for (s, label) in [
                (ExportScope::Song, tr!("export-scope-song")),
                (ExportScope::Range, tr!("export-scope-range")),
                (ExportScope::Loop, tr!("export-scope-loop")),
            ] {
                let on = self.opts.scope == s;
                let enabled = has_loop || s == ExportScope::Song;
                ui.add_enabled_ui(enabled, |ui| {
                    if choice(ui, on, &label, t) {
                        self.opts.scope = s;
                    }
                });
            }
        });
        if self.opts.scope == ExportScope::Loop {
            ui.horizontal(|ui| {
                let l = ui.label(tr!("export-passes"));
                ui.add(egui::DragValue::new(&mut self.opts.passes).range(1..=99))
                    .labelled_by(l.id);
                ui.weak(tr!("export-passes-hint"));
            });
        }
        if self.opts.scope != ExportScope::Song && !has_loop {
            self.opts.scope = ExportScope::Song;
        }
    }

    fn fx_rows(&mut self, ui: &mut egui::Ui) {
        let o = &mut self.opts;
        ui.horizontal(|ui| {
            let l = ui.label(tr!("export-fade-in"));
            ui.add(
                egui::DragValue::new(&mut o.fade_in)
                    .range(0.0..=30.0)
                    .speed(0.1),
            )
            .labelled_by(l.id);
            let l = ui.label(tr!("export-fade-out"));
            ui.add(
                egui::DragValue::new(&mut o.fade_out)
                    .range(0.0..=30.0)
                    .speed(0.1),
            )
            .labelled_by(l.id);
        });
        ui.horizontal(|ui| {
            let on = ui.checkbox(&mut o.normalize, tr!("export-normalise"));
            let d = egui::DragValue::new(&mut o.normalize_dbfs).range(-24.0..=0.0);
            ui.add_enabled(o.normalize, d.suffix(" dBFS"))
                .labelled_by(on.id);
        });
        ui.checkbox(&mut o.apply_volume, tr!("export-apply-volume"))
            .on_hover_text(tr!("export-apply-volume-tip"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("export-sample-rate"));
            if ui
                .selectable_label(o.rate.is_none(), tr!("export-rate-songs"))
                .clicked()
            {
                o.rate = None;
            }
            for r in lento_control::EXPORT_RATES {
                let label = format!("{} kHz", f64::from(r) / 1000.0);
                if ui.selectable_label(o.rate == Some(r), label).clicked() {
                    o.rate = Some(r);
                }
            }
        });
    }

    fn name_rows(&mut self, ui: &mut egui::Ui, view: &View, song: Option<&Path>) {
        ui.horizontal(|ui| {
            ui.label(tr!("export-name"));
            ui.text_edit_singleline(&mut self.opts.template)
                .on_hover_text("{stem} {ext} {speed} {pitch} {marker} {loop} {n}");
        });
        ui.horizontal(|ui| {
            ui.label(tr!("export-folder"));
            let busy = self.browse.is_some();
            // Leave room for the Browse button: a row wider than the drawer widens the panel
            // and the waveform paints over the drawer's left edge.
            let room = (ui.available_width() - 100.0 - ui.spacing().item_spacing.x).max(60.0);
            let hint = egui::TextEdit::singleline(&mut self.folder)
                .hint_text(tr!("export-folder-hint"))
                .desired_width(room);
            ui.add(hint);
            if ui
                .add_enabled(!busy, button(&tr!("export-browse")))
                .clicked()
            {
                let (tx, rx) = channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::dialog::pick_folder());
                    ctx.request_repaint();
                });
                self.browse = Some(rx);
            }
        });
        self.opts.dir = (!self.folder.trim().is_empty()).then(|| PathBuf::from(self.folder.trim()));
        // The preview: the file name, and the title the file will carry (EXP-031).
        match self.request(view, song) {
            Err(e) => {
                ui.weak(e);
            }
            Ok(req) => {
                ui.label(tr!("export-file", "path" => req.out.display()));
                let title = view.session.media.title.clone().unwrap_or_else(|| {
                    req.song
                        .file_stem()
                        .map_or_else(String::new, |s| s.to_string_lossy().into())
                });
                let (sp, pi) = (
                    req.settings.effective_speed(),
                    req.settings.effective_pitch(),
                );
                ui.label(tr!("export-title", "title" => title_preview(&title, sp, pi)));
            }
        }
    }

    fn run_rows(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        song: Option<&Path>,
        stems: Option<&StemPcm>,
    ) {
        if let Some(req) = self.confirm.clone() {
            let name = file_name(&req.out);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr!("export-exists", "name" => name),
            );
            ui.horizontal(|ui| {
                if ui.add(button(&tr!("export-replace"))).clicked() {
                    self.launch(ExportRequest {
                        overwrite: true,
                        ..req
                    });
                }
                if ui.add(button(&tr!("export-keep"))).clicked() {
                    self.confirm = None;
                    self.status = tr!("export-kept");
                }
            });
            return;
        }
        if self.run.is_some() {
            let bar = egui::ProgressBar::new(self.progress as f32);
            ui.add(if self.decoding {
                bar.text(tr!("export-decoding"))
            } else {
                bar.show_percentage()
            });
            if ui.add(button(&tr!("export-cancel"))).clicked() {
                self.cancel();
            }
        } else if ui
            .add_enabled(song.is_some(), button(&tr!("export-start")))
            .on_hover_text("Ctrl+E")
            .clicked()
        {
            self.start(view, song, stems);
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_batch_into_a_read_only_folder_reports_the_folder_once() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o555)).unwrap();
        if crate::writable::is_writable(&out) {
            return; // running as root: permissions do not stop us
        }
        let v = lento_control::new_view(
            lento_session::Session::default(),
            lento_control::Speed::NORMAL,
            lento_control::Pitch::default(),
        );
        let mut p = ExportPanel::default();
        p.opts.dir = Some(out.clone());
        p.start_batch(
            &v,
            vec![d.path().join("a.wav"), d.path().join("b.wav")],
            None,
            None,
        );
        assert!(!p.running());
        assert!(
            p.status.contains(&out.display().to_string()),
            "{}",
            p.status
        );
        std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_batch_names_files_with_the_track_number() {
        let d = tempfile::tempdir().unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut tracks = Vec::new();
        for n in ["a", "b"] {
            let p = d.path().join(format!("{n}.wav"));
            let mut w = hound::WavWriter::create(&p, spec).unwrap();
            (0..8000).for_each(|i| w.write_sample((i % 50) as i16 * 100).unwrap());
            w.finalize().unwrap();
            tracks.push(p);
        }
        let v = lento_control::new_view(
            lento_session::Session::default(),
            lento_control::Speed::NORMAL,
            lento_control::Pitch::default(),
        );
        let mut p = ExportPanel::default();
        p.opts.dir = Some(d.path().join("out"));
        std::fs::create_dir(d.path().join("out")).unwrap();
        p.start_batch(&v, tracks, None, None);
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while p.running() {
            assert!(std::time::Instant::now() < end);
            p.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(p.status, "Batch exported 2 files");
        assert!(d.path().join("out/1-a-100.wav").exists());
        assert!(d.path().join("out/2-b-100.wav").exists());
    }

    #[test]
    fn a_batch_uses_each_tracks_own_session_and_the_panel_rate() {
        let d = tempfile::tempdir().unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut tracks = Vec::new();
        for (n, f) in [("a", 50), ("b", 60)] {
            let p = d.path().join(format!("{n}.wav"));
            let mut w = hound::WavWriter::create(&p, spec).unwrap();
            (0..8000).for_each(|i| w.write_sample((i % f) as i16 * 100).unwrap());
            w.finalize().unwrap();
            tracks.push(p);
        }
        let store = Store::new(d.path().join("s"));
        let Ok(lento_session::Lookup::Fresh { key }) = store.lookup(&tracks[1]) else {
            panic!("fresh")
        };
        let mut sess = lento_session::Session::default();
        sess.playback.speed = 0.5;
        store.save_for(&tracks[1], &key, &sess).unwrap();
        let v = lento_control::new_view(
            lento_session::Session::default(),
            lento_control::Speed::NORMAL,
            lento_control::Pitch::default(),
        );
        let mut p = ExportPanel::default();
        std::fs::create_dir(d.path().join("out")).unwrap();
        p.opts.dir = Some(d.path().join("out"));
        p.opts.rate = Some(16_000);
        p.start_batch(&v, tracks, Some(store), None);
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while p.running() {
            assert!(std::time::Instant::now() < end);
            p.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(p.status, "Batch exported 2 files");
        let len = |n: &str| {
            let r = hound::WavReader::open(d.path().join("out").join(n)).unwrap();
            (r.spec().sample_rate, r.duration())
        };
        let (ra, a) = len("1-a-100.wav");
        let (rb, b) = len("2-b-50.wav");
        assert_eq!((ra, rb), (16_000, 16_000));
        assert!(
            a.abs_diff(16_000) < 800 && b.abs_diff(32_000) < 1600,
            "{a} {b}"
        );
    }
}
