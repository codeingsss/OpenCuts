//! Project launcher. File probing and persistence run on the editor's task channel.
use crate::{Editor, Event, skin::*};
use anyhow::{Context, Result, ensure};
use eframe::egui::{self, Align, Layout, RichText, vec2};
use opencuts_core::Project;
use opencuts_project::{save, snapshot, update};
use rfd::FileDialog;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Home {
    pub active: bool,
    pub current: Option<(PathBuf, Vec<u8>)>,
    pub recent: Vec<PathBuf>,
    name: String,
    location: String,
    creating: bool,
    filter: String,
}
fn config() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("OpenCuts")
        .join("recent.json")
}
pub fn recent() -> Vec<PathBuf> {
    fs::read(config())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<PathBuf>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.is_absolute() && p.extension().is_some_and(|e| e == "ocproject"))
        .take(15)
        .collect()
}
fn remember(path: &Path) -> Vec<PathBuf> {
    let mut list = recent();
    list.retain(|p| p != path);
    list.insert(0, path.to_owned());
    list.truncate(15);
    let persist = || -> Result<()> {
        let file = config();
        fs::create_dir_all(file.parent().context("Missing app data")?)?;
        fs::write(file, serde_json::to_vec(&list)?)?;
        Ok(())
    };
    if let Err(e) = persist() {
        eprintln!("Recent list: {e}");
    }
    list
}
pub fn opened(path: PathBuf) -> Result<Event> {
    let (p, bytes) = snapshot(&path).with_context(|| {
        format!(
            "프로젝트를 열 수 없습니다. 파일 위치와 형식을 확인하세요. {}",
            path.display()
        )
    })?;
    let list = remember(&path);
    Ok(Event::Open(p, path, bytes, list))
}
fn destination(folder: &str, title: &str) -> Result<PathBuf> {
    let title = title.trim();
    let stem = title
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    ensure!(
        !title.is_empty()
            && !title.ends_with('.')
            && !title
                .chars()
                .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)),
        "폴더 구분자와 특수문자를 제외한 이름을 입력하세요."
    );
    ensure!(
        !matches!(stem.as_str(), "CON" | "AUX" | "NUL" | "PRN")
            && !["COM", "LPT"].iter().any(|p| stem
                .strip_prefix(p)
                .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))),
        "다른 프로젝트 이름을 선택하세요."
    );
    let dir = PathBuf::from(folder.trim());
    ensure!(dir.is_absolute(), "저장할 폴더를 선택하세요.");
    Ok(dir.join(format!("{title}.ocproject")))
}
fn create(path: PathBuf) -> Result<Event> {
    fs::create_dir_all(path.parent().context("저장 폴더가 없습니다.")?)?;
    save(&Project::default(), &path).context(
        "같은 이름의 파일이 있거나 저장할 수 없습니다. 다른 이름 또는 폴더를 선택하세요.",
    )?;
    opened(path)
}
impl Editor {
    pub fn save_current(&mut self, ctx: &egui::Context) {
        if let Some((path, bytes)) = self.home.current.clone() {
            let p = self.project.clone();
            self.task(ctx, move || {
                let data = update(&p, &path, &bytes)?;
                Ok(Event::Saved(path, data))
            });
        }
    }
    pub fn home_screen(&mut self, ctx: &egui::Context) {
        let mut chosen = None;
        let mut create_new = false;
        let busy = self.pending.is_some();
        egui::TopBottomPanel::top("home_brand")
            .exact_height(56.)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(24, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    logo(ui);
                    ui.label(RichText::new("OpenCuts").strong().size(20.));
                    ui.separator();
                    muted(ui, "프로젝트");
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(24))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let w = ui.available_width().min(890.);
                    ui.horizontal_top(|ui| {
                        ui.add_space(((ui.available_width() - w) / 2.).max(0.));
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.add_space((ui.available_height() * 0.09).min(68.));
                            ui.label(RichText::new("프로젝트").strong().size(29.));
                            ui.add_space(14.);
                            if self.home.creating {
                                card().inner_margin(22).show(ui, |ui| {
                                    ui.set_width(w - 44.);
                                    title(ui, "새 프로젝트");
                                    ui.add_space(6.);
                                    muted(ui, "프로젝트 이름");
                                    let name = ui.add(
                                        egui::TextEdit::singleline(&mut self.home.name)
                                            .desired_width(ui.available_width())
                                            .margin(10),
                                    );
                                    let enter = name.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    muted(ui, "저장 폴더");
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.home.location)
                                                .desired_width(ui.available_width() - 112.)
                                                .margin(9),
                                        );
                                        if ui.button("폴더 선택").clicked()
                                            && let Some(dir) = FileDialog::new().pick_folder()
                                        {
                                            self.home.location = dir.display().to_string();
                                        }
                                    });
                                    ui.add_space(8.);
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add(
                                                primary("   프로젝트 만들기   ")
                                                    .min_size(vec2(160., 36.)),
                                            )
                                            .clicked()
                                            || enter
                                        {
                                            create_new = true;
                                        }
                                        if ui.button("취소").clicked()
                                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                                        {
                                            self.home.creating = false;
                                            self.status.clear();
                                        }
                                    });
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let size = vec2((w - 9.) * 0.5, 74.);
                                    if ui.add_sized(size, primary("＋     새 프로젝트")).clicked()
                                    {
                                        self.home.creating = true;
                                        self.status.clear();
                                        if self.home.name.is_empty() {
                                            let mut num = 1;
                                            loop {
                                                let name = format!("새 프로젝트 {num}");
                                                if !self.home.recent.iter().any(|p| {
                                                    p.file_stem()
                                                        .is_some_and(|s| s == name.as_str())
                                                }) {
                                                    self.home.name = name;
                                                    break;
                                                }
                                                num += 1;
                                            }
                                        }
                                        if self.home.location.is_empty() {
                                            self.home.location = std::env::var_os("USERPROFILE")
                                                .or_else(|| std::env::var_os("HOME"))
                                                .map(|v| {
                                                    PathBuf::from(v)
                                                        .join("Videos/OpenCuts")
                                                        .display()
                                                        .to_string()
                                                })
                                                .unwrap_or_default();
                                        }
                                    }
                                    if ui
                                        .add_sized(
                                            size,
                                            egui::Button::new("프로젝트 열기").corner_radius(7.),
                                        )
                                        .clicked()
                                    {
                                        chosen = FileDialog::new()
                                            .add_filter("OpenCuts", &["ocproject"])
                                            .pick_file();
                                    }
                                });
                            }
                            ui.add_space(8.);
                            if busy {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    muted(ui, "준비 중");
                                });
                            } else if !self.status.is_empty() {
                                ui.colored_label(egui::Color32::LIGHT_RED, &self.status);
                            }
                            ui.add_space(18.);
                            ui.horizontal(|ui| {
                                title(ui, "최근 프로젝트");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !self.home.recent.is_empty() {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.home.filter)
                                                .desired_width(210.)
                                                .hint_text("프로젝트 검색"),
                                        );
                                    }
                                });
                            });
                            ui.separator();
                            if self.home.recent.is_empty() {
                                muted(ui, "프로젝트를 만들거나 열면 여기에 표시됩니다.");
                            }
                            let query = self.home.filter.to_lowercase();
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for path in &self.home.recent {
                                    let name =
                                        path.file_stem().unwrap_or_default().to_string_lossy();
                                    if !name.to_lowercase().contains(&query) {
                                        continue;
                                    }
                                    let (r, res) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 65.),
                                        egui::Sense::click(),
                                    );
                                    let paint = ui.painter_at(r);
                                    paint.rect_filled(
                                        r,
                                        7.,
                                        if res.hovered() { LIFT } else { PANEL },
                                    );
                                    paint.text(
                                        r.left_center() + vec2(17., 0.),
                                        egui::Align2::LEFT_CENTER,
                                        "OC",
                                        egui::FontId::monospace(17.),
                                        MINT,
                                    );
                                    paint.text(
                                        r.min + vec2(65., 10.),
                                        egui::Align2::LEFT_TOP,
                                        name,
                                        egui::FontId::proportional(16.),
                                        WHITE,
                                    );
                                    paint.text(
                                        r.min + vec2(65., 36.),
                                        egui::Align2::LEFT_TOP,
                                        path.display().to_string(),
                                        egui::FontId::proportional(12.),
                                        MUTED,
                                    );
                                    if res
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        chosen = Some(path.clone());
                                    }
                                }
                            });
                        });
                    });
                });
            });
        if create_new {
            match destination(&self.home.location, &self.home.name) {
                Ok(path) => self.task(ctx, move || create(path)),
                Err(e) => self.status = e.to_string(),
            }
        } else if let Some(path) = chosen {
            self.launch_project(ctx, path);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_names() -> Result<()> {
        let d = std::env::current_dir()?;
        for name in ["../bad", "", "CON", "a/b", "LPT1"] {
            assert!(destination(&d.to_string_lossy(), name).is_err());
        }
        assert_eq!(
            destination(&d.to_string_lossy(), "첫 편집")?,
            d.join("첫 편집.ocproject")
        );
        Ok(())
    }
}

#[cfg(test)]
mod launcher_tests {
    use super::*;
    #[test]
    fn startup_requires_a_project_and_reopens_saved_edits() -> Result<()> {
        let ctx = egui::Context::default();
        crate::skin::apply(&ctx);
        let mut app = Editor::default();
        assert!(!app.home.active);
        let mut draw = |events| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 720.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.home_screen(ctx),
            );
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(label) if label.galley.text().contains("새 프로젝트") => {
                    Some(label.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let pos = draw(vec![]).expect("Create button");
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(app.home.creating);
        assert!(!app.home.active);
        let path = std::env::temp_dir().join(format!(
            "oc-{}-{}.ocproject",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let p = Project::default();
        save(&p, &path)?;
        let (loaded, bytes) = snapshot(&path)?;
        app.accept(Event::Open(
            loaded,
            path.clone(),
            bytes.clone(),
            vec![path.clone()],
        ));
        assert!(app.home.active);
        app.edit(opencuts_core::Command::Append(opencuts_core::Clip {
            path: std::env::current_exe()?,
            start: 0,
            end: 5_000_000_000,
            duration: 5_000_000_000,
            codec: "fixture".to_string(),
            audio: vec![],
            adjust: Default::default(),
        }));
        app.edit(opencuts_core::Command::Split {
            index: 0,
            at: 2_000_000_000,
        });
        app.save_current(&ctx);
        let answer = app
            .pending
            .take()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))??;
        app.accept(answer);
        assert!(!app.dirty);
        let (restored, _) = snapshot(&path)?;
        assert_eq!(restored, app.project);
        assert_eq!(restored.clips.len(), 2);
        fs::remove_file(&path)?;
        Ok(())
    }
}
