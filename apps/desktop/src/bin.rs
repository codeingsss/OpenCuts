use crate::skin::*;
use eframe::egui::{self, Align2, Color32 as C, FontId, Rect, Stroke, StrokeKind, pos2, vec2};
use opencuts_core::MediaKind;
use opencuts_core::{Clip, Project};
use opencuts_media::{Tools, assets::THUMB};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub struct Art {
    pub image: Option<egui::TextureHandle>,
    pub peaks: Vec<Vec<f32>>,
    pub film: Vec<egui::TextureHandle>,
    pub error: String,
}
enum Decoded {
    Tile(Vec<u8>),
    Image(Vec<u8>),
    Wave(usize, Vec<f32>),
    Error(String),
}
#[derive(Default)]
pub struct Bin {
    pub sources: Vec<Clip>,
    pub art: HashMap<PathBuf, Art>,
    todo: VecDeque<Clip>,
    active: Option<(PathBuf, Receiver<Decoded>)>,
    search: String,
}
pub fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
impl Bin {
    #[cfg(feature = "ui-check")]
    pub(crate) fn ready_for_visual_check(&self, project: &Project) -> bool {
        self.active.is_none()
            && self.todo.is_empty()
            && project.clips.iter().all(|clip| {
                self.art.get(&clip.path).is_some_and(|art| {
                    !art.error.is_empty()
                        || (clip.kind == MediaKind::Audio || art.image.is_some())
                            && art.peaks.len() >= clip.audio.len()
                })
            })
    }

    pub fn sync(&mut self, p: &Project) {
        for clip in &p.clips {
            if self.art.contains_key(&clip.path) {
                continue;
            }
            let mut full = clip.clone();
            full.start = 0;
            full.end = full.duration;
            self.sources.push(full.clone());
            self.art.insert(clip.path.clone(), Art::default());
            self.todo.push_back(full);
        }
    }
    pub fn update(&mut self, ctx: &egui::Context) {
        if let Some((path, rx)) = &self.active {
            match rx.try_recv() {
                Ok(event) => {
                    if let Some(art) = self.art.get_mut(path) {
                        match event {
                            Decoded::Image(bytes) => {
                                art.image = Some(ctx.load_texture(
                                    "Source",
                                    egui::ColorImage::from_rgb(THUMB, &bytes),
                                    egui::TextureOptions::LINEAR,
                                ))
                            }
                            Decoded::Tile(data) => art.film.push(ctx.load_texture(
                                "Timeline",
                                egui::ColorImage::from_rgb(THUMB, &data),
                                egui::TextureOptions::LINEAR,
                            )),
                            Decoded::Wave(track, peaks) => {
                                art.peaks.resize(track + 1, Vec::new());
                                art.peaks[track] = peaks;
                            }
                            Decoded::Error(e) => art.error = e,
                        }
                    }
                    ctx.request_repaint();
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.active = None,
            }
        }
        if let Some(clip) = self.todo.pop_front() {
            let (tx, rx) = mpsc::sync_channel(2);
            self.active = Some((clip.path.clone(), rx));
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let work = || -> anyhow::Result<()> {
                    let tools = Tools::discover()?;
                    if clip.kind != MediaKind::Audio {
                        if tx.send(Decoded::Image(tools.thumbnail(&clip)?)).is_err() {
                            return Ok(());
                        }
                        ctx.request_repaint();
                        for slot in 0..8 {
                            if let Ok(data) =
                                tools.tile(&clip, (clip.duration / 16) * (2 * slot + 1))
                            {
                                if tx.send(Decoded::Tile(data)).is_err() {
                                    return Ok(());
                                }
                                ctx.request_repaint();
                            }
                        }
                    }
                    for track in 0..clip.audio.len() {
                        if tx
                            .send(Decoded::Wave(track, tools.peaks_for(&clip, track)?))
                            .is_err()
                        {
                            return Ok(());
                        }
                        ctx.request_repaint();
                    }
                    Ok(())
                };
                if let Err(e) = work() {
                    let _ = tx.send(Decoded::Error(format!("{e:#}")));
                }
                drop(tx);
                ctx.request_repaint();
            });
        }
    }
    pub fn draw(&mut self, ui: &mut egui::Ui, p: &Project, index: usize) -> Option<Clip> {
        let mut append = None;
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("파일 검색")
                .desired_width(ui.available_width())
                .margin(egui::Margin::symmetric(9, 7)),
        );
        ui.add_space(3.);
        let query = self.search.to_lowercase();
        let visible = self
            .sources
            .iter()
            .filter(|c| name(&c.path).to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        ui.horizontal(|ui| {
            title(ui, "로컬 미디어");
            muted(ui, visible.len().to_string());
        });
        if self.sources.is_empty() {
            let w = ui.available_width();
            let (rect, response) = ui.allocate_exact_size(vec2(w, 138.), egui::Sense::click());
            let paint = ui.painter();
            paint.rect_filled(rect, 7., BG);
            paint.rect_stroke(
                rect,
                7.,
                Stroke::new(1.0_f32, if response.hovered() { MINT } else { BORDER }),
                StrokeKind::Inside,
            );
            let center = rect.center();
            paint.circle_filled(center - vec2(0., 20.), 17., LIFT);
            paint.text(
                center - vec2(0., 21.),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(26.),
                MINT,
            );
            paint.text(
                center + vec2(0., 19.),
                Align2::CENTER_CENTER,
                "\u{bbf8}\u{b514}\u{c5b4} \u{d30c}\u{c77c} \u{ac00}\u{c838}\u{c624}\u{ae30}",
                FontId::proportional(14.),
                WHITE,
            );
            paint.text(
                center + vec2(0., 41.),
                Align2::CENTER_CENTER,
                "클릭하거나 여기로 끌어오세요",
                FontId::proportional(12.),
                MUTED,
            );
            if response.clicked() {
                ui.data_mut(|d| d.insert_temp("import_media".into(), true));
            }
            return None;
        }
        let cols = if ui.available_width() >= 208. { 2 } else { 1 };
        let width =
            (ui.available_width() - ui.spacing().item_spacing.x * (cols - 1) as f32) / cols as f32;
        let h = width * 9. / 16.;
        egui::ScrollArea::vertical()
            .id_salt("media_bin")
            .auto_shrink([false, false])
            .show_rows(ui, h + 25., visible.len().div_ceil(cols), |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        for c in visible.iter().skip(row * cols).take(cols) {
                            let (box_rect, response) = ui.allocate_exact_size(
                                vec2(width, h + 24.),
                                egui::Sense::click_and_drag(),
                            );
                            response.dnd_set_drag_payload((*c).clone());
                            if response.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            }
                            let rect = Rect::from_min_size(box_rect.min, vec2(width, h));
                            let paint = ui.painter_at(box_rect);
                            paint.rect_filled(rect, 5., BG);
                            let active = p.clips.get(index).is_some_and(|v| v.path == c.path);
                            let art = self.art.get(&c.path);
                            if let Some(img) = art.and_then(|a| a.image.as_ref()) {
                                paint.image(
                                    img.id(),
                                    rect,
                                    Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
                                    C::WHITE,
                                );
                            } else {
                                paint.text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    if art.is_some_and(|a| !a.error.is_empty()) {
                                        "오프라인"
                                    } else if c.kind == MediaKind::Audio {
                                        "AUDIO"
                                    } else {
                                        "..."
                                    },
                                    FontId::proportional(12.),
                                    MUTED,
                                );
                            }
                            let badge = Rect::from_min_size(
                                rect.left_bottom() + vec2(4., -20.),
                                vec2(47., 16.),
                            );
                            paint.rect_filled(badge, 3., C::from_black_alpha(192));
                            paint.text(
                                badge.center(),
                                Align2::CENTER_CENTER,
                                format!(
                                    "{:02}:{:02}",
                                    c.duration / 60_000_000_000,
                                    c.duration / 1_000_000_000 % 60
                                ),
                                FontId::monospace(10.),
                                WHITE,
                            );
                            if active || response.hovered() {
                                paint.rect_stroke(
                                    rect,
                                    4.,
                                    Stroke::new(1.5_f32, MINT),
                                    StrokeKind::Inside,
                                );
                            }
                            let plus = rect.right_bottom() - vec2(14., 14.);
                            paint.circle_filled(plus, 10., MINT);
                            paint.text(
                                plus,
                                Align2::CENTER_CENTER,
                                "+",
                                FontId::proportional(16.),
                                BG,
                            );
                            paint.text(
                                box_rect.left_bottom() - vec2(0., 4.),
                                Align2::LEFT_BOTTOM,
                                name(&c.path),
                                FontId::proportional(12.),
                                if active { MINT } else { WHITE },
                            );
                            if response
                                .on_hover_text(format!("타임라인 끝에 추가\n{}", c.path.display()))
                                .clicked()
                            {
                                append = Some((*c).clone());
                            }
                        }
                    });
                }
            });
        append
    }
}
