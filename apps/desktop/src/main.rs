mod timeline;
use anyhow::{Result, ensure};
use eframe::egui;
use opencuts_core::{Command, Project};
use opencuts_media::Tools;
use opencuts_project::{load, save};
use rfd::FileDialog;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum Event {
    Open(Project),
    Edited(Project),
    Info(String),
    Saved(String),
}
#[derive(Default)]
struct Editor {
    project: Project,
    selected: usize,
    pending: Option<Receiver<Result<Event>>>,
    status: String,
    undo: Vec<Project>,
    redo: Vec<Project>,
    encoder: String,
    dirty: bool,
}

impl Editor {
    fn task(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Result<Event> + Send + 'static) {
        let (ctx, (tx, rx)) = (ctx.clone(), mpsc::channel());
        self.pending = Some(rx);
        self.status = "Working...".into();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }
    fn accept(&mut self, e: Event) {
        self.status.clear();
        match e {
            Event::Info(s) => self.status = s,
            Event::Saved(s) => {
                self.status = s;
                self.dirty = false;
            }
            Event::Open(p) => {
                self.project = p;
                self.undo.clear();
                self.redo.clear();
                self.selected = 0;
                self.dirty = false;
            }
            Event::Edited(p) => {
                if p.clips.len() > self.project.clips.len() {
                    self.selected = p.clips.len() - 1;
                }
                self.undo.push(std::mem::replace(&mut self.project, p));
                if self.undo.len() > 50 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.dirty = true;
                self.selected = self
                    .selected
                    .min(self.project.clips.len().saturating_sub(1));
            }
        }
    }
    fn edit(&mut self, cmd: Command) {
        match self.project.apply(cmd) {
            Ok(p) => self.accept(Event::Edited(p)),
            Err(e) => self.status = e.to_string(),
        }
    }
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.heading(
                egui::RichText::new("OpenCuts").color(egui::Color32::from_rgb(87, 222, 195)),
            );
            if ui.button("Import video").clicked()
                && let Some(path) = FileDialog::new().pick_file()
            {
                let p = self.project.clone();

                self.task(&ctx, move || {
                    Ok(Event::Edited(p.apply(Command::Append(
                        Tools::discover()?.probe(&path)?,
                    ))?))
                });
            }
            if ui.button("Open project").clicked()
                && (!self.dirty
                    || rfd::MessageDialog::new()
                        .set_title("Discard unsaved edits?")
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        == rfd::MessageDialogResult::Yes)
                && let Some(path) = FileDialog::new()
                    .add_filter("OpenCuts", &["ocproject"])
                    .pick_file()
            {
                self.task(&ctx, move || Ok(Event::Open(load(&path)?)));
            }
            if ui.button("Save as").clicked()
                && let Some(path) = FileDialog::new()
                    .set_file_name("edit.ocproject")
                    .save_file()
            {
                let p = self.project.clone();
                self.task(&ctx, move || {
                    save(&p, &path)?;
                    Ok(Event::Saved(format!("Saved {}", path.display())))
                });
            }
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                .clicked()
                && let Some(p) = self.undo.pop()
            {
                self.redo.push(std::mem::replace(&mut self.project, p));
                self.dirty = true;
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                .clicked()
                && let Some(p) = self.redo.pop()
            {
                self.undo.push(std::mem::replace(&mut self.project, p));
                self.dirty = true;
            }
            if ui.button("Theme").clicked() {
                ctx.set_visuals(if ui.visuals().dark_mode {
                    egui::Visuals::light()
                } else {
                    egui::Visuals::dark()
                });
            }
        });
    }
    fn inspector(&mut self, ui: &mut egui::Ui) {
        let i = self.selected;
        let Some(c) = self.project.clips.get(i).cloned() else {
            ui.heading("Import video to start");
            return;
        };
        ui.heading(c.path.file_name().unwrap_or_default().to_string_lossy());
        ui.label(format!("{}   |   {}", c.codec, c.audio.join(" / ")));
        let ctx = ui.ctx().clone();
        let mut a = c.start as f64 / 1e9;
        let mut b = c.end as f64 / 1e9;
        ui.horizontal_wrapped(|ui| {
            ui.label("In / Out (s)");
            let left = ui.add(egui::DragValue::new(&mut a).speed(0.01).max_decimals(6));
            let right = ui.add(egui::DragValue::new(&mut b).speed(0.01).max_decimals(6));
            if left.changed() || right.changed() {
                self.edit(Command::Trim {
                    index: i,
                    start: (a * 1e9).round() as u64,
                    end: (b * 1e9).round() as u64,
                });
            }
            if ui.button("Split halfway").clicked() {
                self.edit(Command::Split {
                    index: i,
                    at: c.start + (c.end - c.start) / 2,
                });
            }
            if ui.button("Remove").clicked() {
                self.edit(Command::Remove(i));
            }
            if ui.button("Play selection").clicked() {
                self.task(&ctx, move || {
                    ensure!(
                        Tools::discover()?.play(&c)?.wait()?.success(),
                        "Playback failed"
                    );
                    Ok(Event::Info("Playback ended".into()))
                });
            }
        });
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("codec")
                .selected_text(&self.encoder)
                .show_ui(ui, |ui| {
                    for enc in [
                        "libx264",
                        "libx265",
                        "mpeg4",
                        "h264_nvenc",
                        "h264_qsv",
                        "h264_amf",
                    ] {
                        ui.selectable_value(&mut self.encoder, enc.to_string(), enc);
                    }
                });
            if ui.button("Export MP4").clicked()
                && let Some(path) = FileDialog::new().set_file_name("render.mp4").save_file()
            {
                let p = self.project.clone();
                let enc = self.encoder.clone();
                self.task(&ctx, move || {
                    Tools::discover()?.export(&p, &enc, &path)?;
                    Ok(Event::Info(format!("Exported {}", path.display())))
                });
            }
            ui.label("720p / 30 fps / first audio stream");
        });
    }
}
impl eframe::App for Editor {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(rx) = &self.pending {
            let res = rx.try_recv();
            if !matches!(res, Err(TryRecvError::Empty)) {
                self.pending = None;
                match res {
                    Ok(Ok(event)) => self.accept(event),
                    Ok(Err(e)) => self.status = format!("{e:#}"),
                    Err(_) => self.status = "Worker disconnected".into(),
                }
            }
        }
        self.selected = self
            .selected
            .min(self.project.clips.len().saturating_sub(1));
        if self.dirty
            && ctx.input(|i| i.viewport().close_requested())
            && rfd::MessageDialog::new()
                .set_title("Discard unsaved edits and close?")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                != rfd::MessageDialogResult::Yes
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_enabled_ui(self.pending.is_none(), |ui| {
                self.toolbar(ui);
                ui.separator();
                self.inspector(ui);
                ui.add_space(18.);
                timeline::draw(ui, &self.project, &mut self.selected);
            });
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(&self.status);
            });
        });
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "OpenCuts",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            let mut editor = Editor {
                encoder: "libx264".into(),
                ..Default::default()
            };
            editor.task(&cc.egui_ctx, || {
                Tools::discover()?;
                Ok(Event::Info("Codec tools ready".into()))
            });
            Ok(Box::new(editor))
        }),
    )
}
