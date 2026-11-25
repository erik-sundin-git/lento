// SPDX-License-Identifier: GPL-3.0-or-later
//! The Export tab of the drawer (M4-18; SPEC-GUI-014, SPEC-EXP-031, SPEC-EXP-040): format,
//! quality, range, fades, normalisation, name template and folder. The export runs on its
//! own thread (`control::ExportRun`); this file only draws, shows progress and asks before
//! replacing a file. The logic is `control::export`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lento_control::{
    ExportFmt, ExportOpts, ExportRequest, ExportRun, ExportScope, ExportUpdate, View, title_preview,
};

use crate::theme::{MIN_CONTROL, Tokens};

/// What the tab remembers between frames.
#[derive(Debug, Default)]
pub struct ExportPanel {
    pub opts: ExportOpts,
    run: Option<ExportRun>,
    /// 0..=1 while an export runs.
    progress: f64,
    /// The last result, or why nothing started.
    pub status: String,
    /// A request waiting for the user's yes to replace an existing file (EXP-031 AC2).
    confirm: Option<ExportRequest>,
    /// The folder as typed; empty means next to the song.
    folder: String,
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
        self.run.is_some()
    }

    /// Takes in what the export thread reported; call once per frame.
    pub fn poll(&mut self) {
        let Some(run) = self.run.as_mut() else { return };
        for u in run.poll() {
            match u {
                ExportUpdate::Progress(p) => self.progress = p,
                ExportUpdate::Done(p) => self.status = format!("Exported {}", p.display()),
                ExportUpdate::Cancelled => self.status = "Export cancelled".into(),
                ExportUpdate::Failed(e) => self.status = format!("Export failed: {e}"),
            }
        }
        if run.finished() {
            self.run = None;
        }
    }

    /// Builds the request for the song and options; `Err` says what is missing.
    pub fn request(&self, view: &View, song: Option<&Path>) -> Result<ExportRequest, String> {
        let song = song.ok_or("open a song first")?.to_path_buf();
        let settings = self.opts.settings(view)?;
        let out = self.opts.target(&settings, &song)?;
        Ok(ExportRequest {
            song,
            out,
            settings,
            format: self.opts.format(),
            overwrite: false,
        })
    }

    /// The Export button: starts at once, or asks first when the file exists.
    pub fn start(&mut self, view: &View, song: Option<&Path>) {
        if self.run.is_some() {
            return;
        }
        match self.request(view, song) {
            Err(e) => self.status = e,
            Ok(req) if req.needs_confirm() => self.confirm = Some(req),
            Ok(req) => self.launch(req),
        }
    }

    fn launch(&mut self, req: ExportRequest) {
        self.status.clear();
        self.progress = 0.0;
        self.confirm = None;
        self.run = Some(ExportRun::start(req));
    }

    pub fn cancel(&mut self) {
        if let Some(r) = &self.run {
            r.cancel();
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &View, song: Option<&Path>, t: &Tokens) {
        self.poll();
        if self.run.is_some() {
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
        self.run_rows(ui, view, song);
    }

    fn format_rows(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        ui.horizontal_wrapped(|ui| {
            for f in ExportFmt::ALL {
                if choice(ui, self.opts.fmt == f, f.label(), t) {
                    self.opts.fmt = f;
                }
            }
        });
        let o = &mut self.opts;
        ui.horizontal(|ui| match o.fmt {
            ExportFmt::Ogg => {
                let l = ui.label("Quality");
                ui.add(egui::DragValue::new(&mut o.ogg_quality).range(0..=10))
                    .labelled_by(l.id);
            }
            ExportFmt::Opus => {
                let l = ui.label("Bitrate kbit/s");
                ui.add(egui::DragValue::new(&mut o.opus_kbps).range(32..=256))
                    .labelled_by(l.id);
            }
            ExportFmt::Mp3 => {
                let l = ui.label("VBR quality (0 best)");
                ui.add(egui::DragValue::new(&mut o.mp3_vbr).range(0..=9))
                    .labelled_by(l.id);
            }
            _ => {
                ui.weak("Lossless: bit depth is in the format");
            }
        });
    }

    fn range_rows(&mut self, ui: &mut egui::Ui, view: &View, t: &Tokens) {
        let has_loop = view.region.is_some();
        ui.horizontal_wrapped(|ui| {
            for (s, label) in [
                (ExportScope::Song, "Whole song"),
                (ExportScope::Range, "A-B range"),
                (ExportScope::Loop, "Loop x N"),
            ] {
                let on = self.opts.scope == s;
                let enabled = has_loop || s == ExportScope::Song;
                ui.add_enabled_ui(enabled, |ui| {
                    if choice(ui, on, label, t) {
                        self.opts.scope = s;
                    }
                });
            }
        });
        if self.opts.scope == ExportScope::Loop {
            ui.horizontal(|ui| {
                let l = ui.label("Passes");
                ui.add(egui::DragValue::new(&mut self.opts.passes).range(1..=99))
                    .labelled_by(l.id);
                ui.weak("gap, count-in and pre-roll as set for practice");
            });
        }
        if self.opts.scope != ExportScope::Song && !has_loop {
            self.opts.scope = ExportScope::Song;
        }
    }

    fn fx_rows(&mut self, ui: &mut egui::Ui) {
        let o = &mut self.opts;
        ui.horizontal(|ui| {
            let l = ui.label("Fade in s");
            ui.add(
                egui::DragValue::new(&mut o.fade_in)
                    .range(0.0..=30.0)
                    .speed(0.1),
            )
            .labelled_by(l.id);
            let l = ui.label("Fade out s");
            ui.add(
                egui::DragValue::new(&mut o.fade_out)
                    .range(0.0..=30.0)
                    .speed(0.1),
            )
            .labelled_by(l.id);
        });
        ui.horizontal(|ui| {
            let on = ui.checkbox(&mut o.normalize, "Normalise peak to");
            let d = egui::DragValue::new(&mut o.normalize_dbfs).range(-24.0..=0.0);
            ui.add_enabled(o.normalize, d.suffix(" dBFS"))
                .labelled_by(on.id);
        });
    }

    fn name_rows(&mut self, ui: &mut egui::Ui, view: &View, song: Option<&Path>) {
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut self.opts.template)
                .on_hover_text("{stem} {ext} {speed} {pitch} {marker} {loop} {n}");
        });
        ui.horizontal(|ui| {
            ui.label("Folder");
            let hint = egui::TextEdit::singleline(&mut self.folder).hint_text("next to the song");
            ui.add(hint);
        });
        self.opts.dir = (!self.folder.trim().is_empty()).then(|| PathBuf::from(self.folder.trim()));
        // The preview: the file name, and the title the file will carry (EXP-031).
        match self.request(view, song) {
            Err(e) => {
                ui.weak(e);
            }
            Ok(req) => {
                ui.label(format!("File: {}", req.out.display()));
                let title = view.session.media.title.clone().unwrap_or_else(|| {
                    req.song
                        .file_stem()
                        .map_or_else(String::new, |s| s.to_string_lossy().into())
                });
                let (sp, pi) = (
                    req.settings.effective_speed(),
                    req.settings.effective_pitch(),
                );
                ui.label(format!("Title: {}", title_preview(&title, sp, pi)));
            }
        }
    }

    fn run_rows(&mut self, ui: &mut egui::Ui, view: &View, song: Option<&Path>) {
        if let Some(req) = self.confirm.clone() {
            let name = file_name(&req.out);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{name} exists. Replace it?"),
            );
            ui.horizontal(|ui| {
                if ui.add(button("Replace")).clicked() {
                    self.launch(ExportRequest {
                        overwrite: true,
                        ..req
                    });
                }
                if ui.add(button("Keep it")).clicked() {
                    self.confirm = None;
                    self.status = "Kept the existing file".into();
                }
            });
            return;
        }
        if self.run.is_some() {
            ui.add(egui::ProgressBar::new(self.progress as f32).show_percentage());
            if ui.add(button("Cancel export")).clicked() {
                self.cancel();
            }
        } else if ui
            .add_enabled(song.is_some(), button("Start export"))
            .on_hover_text("Ctrl+E")
            .clicked()
        {
            self.start(view, song);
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
