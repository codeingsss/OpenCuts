//! Project launcher. File probing and persistence run on the editor's task channel.
use crate::{Editor, Event, OpenedProject, skin::*};
use anyhow::{Context, Result, ensure};
use eframe::egui::{self, Align, Layout, RichText, vec2};
use opencuts_core::Project;
use opencuts_project::{read_recovery, save, snapshot, update};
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
    pub(crate) creating: bool,
    library_only: bool,
    filter: String,
    recent_store: Option<PathBuf>,
}
fn config() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("OpenCuts")
        .join("recent.json")
}
fn recent_at(file: &Path) -> Vec<PathBuf> {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<PathBuf>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.is_absolute() && p.extension().is_some_and(|e| e == "ocproject"))
        .take(15)
        .collect()
}
pub fn recent() -> Vec<PathBuf> {
    recent_at(&config())
}
fn remember_at(path: &Path, file: &Path) -> Vec<PathBuf> {
    let mut list = recent_at(file);
    list.retain(|p| p != path);
    list.insert(0, path.to_owned());
    list.truncate(15);
    let persist = || -> Result<()> {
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
    opened_at(path, &config())
}
fn opened_at(path: PathBuf, recent_file: &Path) -> Result<Event> {
    let (project, bytes) = snapshot(&path).with_context(|| {
        format!(
            "프로젝트를 열 수 없습니다. 파일 위치와 형식을 확인하세요. {}",
            path.display()
        )
    })?;
    let (recovery, recovery_warning) = match read_recovery(&path, &project) {
        Ok(recovery) => (recovery, None),
        Err(error) => (
            None,
            Some(format!(
                "복구 파일을 읽지 못했습니다: {error:#}. 원본 프로젝트를 열었습니다."
            )),
        ),
    };
    let list = remember_at(&path, recent_file);
    Ok(Event::Open(Box::new(OpenedProject {
        project,
        path,
        bytes,
        recent: list,
        recovery,
        recovery_warning,
    })))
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
fn create(path: PathBuf, recent_file: PathBuf) -> Result<Event> {
    fs::create_dir_all(path.parent().context("저장 폴더가 없습니다.")?)?;
    save(&Project::default(), &path).context(
        "같은 이름의 파일이 있거나 저장할 수 없습니다. 다른 이름 또는 폴더를 선택하세요.",
    )?;
    opened_at(path, &recent_file)
}
impl Editor {
    #[cfg(feature = "ui-check")]
    pub(crate) fn visual_create_form(&mut self) {
        self.new_form();
        self.home.name = "새 프로젝트 1".into();
        self.home.location = "C:\\Users\\Public\\Videos\\OpenCuts".into();
        self.home.recent.clear();
    }

    pub(crate) fn new_form(&mut self) {
        self.home.creating = true;
        self.status.clear();
        if self.home.name.is_empty() {
            let mut num = 1;
            loop {
                let name = format!("새 프로젝트 {num}");
                if !self
                    .home
                    .recent
                    .iter()
                    .any(|p| p.file_stem().is_some_and(|s| s == name.as_str()))
                {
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

    pub fn save_current(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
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
        egui::SidePanel::left("project_navigation")
            .exact_width(204.)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(16))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.add_space(18.);
                    muted(ui, "작업 공간");
                    ui.add_space(4.);
                    for (label, library) in [("홈", false), ("프로젝트 목록", true)] {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new(label).color(
                                    if self.home.library_only == library && !self.home.creating {
                                        MINT
                                    } else {
                                        WHITE
                                    },
                                ))
                                .fill(
                                    if self.home.library_only == library && !self.home.creating {
                                        LIFT
                                    } else {
                                        PANEL
                                    },
                                )
                                .min_size(vec2(ui.available_width(), 38.)),
                            )
                            .clicked()
                        {
                            self.home.library_only = library;
                            self.home.creating = false;
                            self.status.clear();
                        }
                    }
                    ui.add_space(14.);
                    ui.separator();
                    if ui
                        .add_sized(
                            [ui.available_width(), 38.],
                            egui::Button::new("프로젝트 열기"),
                        )
                        .clicked()
                    {
                        chosen = FileDialog::new()
                            .add_filter("OpenCuts", &["ocproject"])
                            .pick_file();
                    }
                    if self.home.library_only
                        && !self.home.creating
                        && ui
                            .add(
                                primary("＋ 새 프로젝트").min_size(vec2(ui.available_width(), 38.)),
                            )
                            .clicked()
                    {
                        self.new_form();
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(24))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let w = ui.available_width().min(1200.);
                    ui.horizontal_top(|ui| {
                        ui.add_space(((ui.available_width() - w) / 2.).max(0.));
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.add_space(12.);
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
                            } else if !self.home.library_only {
                                let (box_rect, res) =
                                    ui.allocate_exact_size(vec2(w, 145.), egui::Sense::click());
                                let pen = ui.painter_at(box_rect);
                                pen.rect_filled(
                                    box_rect,
                                    13.,
                                    if res.hovered() {
                                        egui::Color32::from_rgb(110, 242, 216)
                                    } else {
                                        MINT
                                    },
                                );
                                let mid = box_rect.center();
                                for i in 0..14 {
                                    let start = egui::pos2(
                                        box_rect.right() - 290. + i as f32 * 22.,
                                        box_rect.bottom(),
                                    );
                                    let color = egui::Color32::from_black_alpha(8 + i * 2);
                                    pen.line_segment(
                                        [start, start + vec2(124., -145.)],
                                        egui::Stroke::new(9.0_f32, color),
                                    );
                                }
                                pen.text(
                                    mid,
                                    egui::Align2::CENTER_CENTER,
                                    "＋   새 프로젝트",
                                    egui::FontId::proportional(23.),
                                    BG,
                                );
                                if res
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.new_form();
                                }
                            }
                            ui.add_space(8.);
                            if busy {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    muted(ui, "준비 중");
                                });
                            } else if !self.status.is_empty() && self.status != "Codec tools ready"
                            {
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
                                ui.add_space(30.);
                                ui.vertical_centered(|ui| {
                                    muted(ui, "아직 프로젝트가 없습니다.");
                                    if ui.button("기존 파일 열기").clicked() {
                                        chosen = FileDialog::new()
                                            .add_filter("OpenCuts", &["ocproject"])
                                            .pick_file();
                                    }
                                });
                            }
                            let query = self.home.filter.to_lowercase();
                            let cols = (w / 224.).floor().max(1.) as usize;
                            let width = (w - (cols - 1) as f32 * 12. - 12.) / cols as f32;
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                ui.spacing_mut().item_spacing = vec2(12., 12.);
                                ui.horizontal_wrapped(|ui| {
                                    for path in &self.home.recent {
                                        let label =
                                            path.file_stem().unwrap_or_default().to_string_lossy();
                                        if !label.to_lowercase().contains(&query) {
                                            continue;
                                        }
                                        let (r, response) = ui.allocate_exact_size(
                                            vec2(width, width * 0.53 + 56.),
                                            egui::Sense::click(),
                                        );
                                        let paint = ui.painter_at(r);
                                        paint.rect_filled(
                                            r,
                                            8.,
                                            if response.hovered() { LIFT } else { PANEL },
                                        );
                                        let cover = egui::Rect::from_min_size(
                                            r.min,
                                            vec2(width, width * 0.53),
                                        );
                                        let hash = label
                                            .bytes()
                                            .fold(0_usize, |a, v| a.wrapping_mul(31) + v as usize);
                                        let palette = [
                                            (24, 88, 90),
                                            (51, 67, 115),
                                            (88, 53, 97),
                                            (39, 96, 124),
                                        ];
                                        let (red, green, blue) = palette[hash % 4];
                                        paint.rect_filled(
                                            cover,
                                            8.,
                                            egui::Color32::from_rgb(red, green, blue),
                                        );
                                        let art = ui.painter_at(cover);
                                        for i in 0..4 {
                                            art.line_segment(
                                                [
                                                    cover.left_bottom()
                                                        + vec2(width * 0.35 + i as f32 * 24., 10.),
                                                    cover.right_top()
                                                        + vec2(i as f32 * 24. - 24., -10.),
                                                ],
                                                egui::Stroke::new(
                                                    12.0_f32,
                                                    egui::Color32::from_white_alpha(21),
                                                ),
                                            );
                                        }
                                        art.text(
                                            cover.center(),
                                            egui::Align2::CENTER_CENTER,
                                            label.chars().take(2).collect::<String>(),
                                            egui::FontId::proportional(26.),
                                            WHITE,
                                        );
                                        paint.text(
                                            cover.left_bottom() + vec2(12., 9.),
                                            egui::Align2::LEFT_TOP,
                                            label,
                                            egui::FontId::proportional(15.),
                                            WHITE,
                                        );
                                        paint.text(
                                            cover.left_bottom() + vec2(12., 30.),
                                            egui::Align2::LEFT_TOP,
                                            "OpenCuts   ·   로컬",
                                            egui::FontId::proportional(12.),
                                            MUTED,
                                        );
                                        if response
                                            .on_hover_text(path.display().to_string())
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
            });
        if create_new {
            match destination(&self.home.location, &self.home.name) {
                Ok(path) => {
                    let recent_file = self.home.recent_store.clone().unwrap_or_else(config);
                    self.task(ctx, move || create(path, recent_file));
                }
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

    #[test]
    fn opening_a_project_offers_recovery_without_replacing_the_source() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        let mut edited = stored.clone();
        edited.tracks[0].locked = true;
        opencuts_project::write_recovery(&edited, &path, &original)?;
        let Event::Open(opened) = opened_at(path.clone(), &folder.path().join("recent.json"))?
        else {
            anyhow::bail!("expected project open event");
        };
        assert_eq!(opened.project, stored);
        assert_eq!(opened.recovery, Some(edited));
        assert_eq!(fs::read(path)?, original);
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
        {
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
        }
        assert!(app.home.creating);
        assert!(!app.home.active);
        let test_dir = std::env::temp_dir().join(format!(
            "oc-home-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        assert!(!test_dir.exists());
        let path = test_dir.join("첫 편집.ocproject");
        let recent_file = test_dir.join("recent.json");
        app.home.name = "첫 편집".into();
        app.home.location = test_dir.display().to_string();
        app.home.recent_store = Some(recent_file.clone());
        {
            let mut form_frame = |events| {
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
                    egui::Shape::Text(label) if label.galley.text().contains("프로젝트 만들기") => {
                        Some(label.visual_bounding_rect().center())
                    }
                    _ => None,
                })
            };
            let create_pos = form_frame(vec![]).context("Create project button")?;
            for pressed in [true, false] {
                form_frame(vec![
                    egui::Event::PointerMoved(create_pos),
                    egui::Event::PointerButton {
                        pos: create_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        let created = app
            .pending
            .take()
            .context("create project worker")?
            .recv_timeout(std::time::Duration::from_secs(5))??;
        app.accept(created);
        assert!(app.home.active);
        assert!(!app.home.creating);
        assert_eq!(app.home.current.as_ref().map(|(path, _)| path), Some(&path));
        assert_eq!(app.home.recent, vec![path.clone()]);
        app.edit(opencuts_core::Command::Append(opencuts_core::Clip {
            timeline_start: None,
            track: 0,
            kind: opencuts_core::MediaKind::Video,
            path: std::env::current_exe()?,
            start: 0,
            end: 5_000_000_000,
            duration: 5_000_000_000,
            codec: "fixture".to_string(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        }));
        app.edit(opencuts_core::Command::Split {
            index: 0,
            at: 2_000_000_000,
        });
        let mut timeline_frame = |events| {
            let mut command = None;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 360.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        command = app.lane.draw(
                            ui,
                            &app.project,
                            &mut app.selected,
                            &mut app.selection,
                            &mut app.monitor,
                            &app.media,
                        );
                    });
                },
            );
            (output, command)
        };
        let (output, _) = timeline_frame(vec![]);
        let clip = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == egui::Color32::from_rgb(18, 128, 126)
                        && rect.rect.height() > 60. =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .context("selected clip in timeline")?;
        let start = clip.center();
        let end = start + egui::vec2(10., 76.);
        timeline_frame(vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        timeline_frame(vec![egui::Event::PointerMoved(end)]);
        let (_, command) = timeline_frame(vec![egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        app.edit(command.context("clip drag command")?);
        assert_eq!(app.project.clips[0].track, 1);
        let previous_bytes = app
            .home
            .current
            .as_ref()
            .context("opened project snapshot")?
            .1
            .clone();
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
        assert_eq!(restored.clips[0].track, 1);
        let backup_dir = test_dir.join(".opencuts-backups");
        let backups = fs::read_dir(&backup_dir)?
            .map(|entry| entry.map(|value| value.path()))
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0])?, previous_bytes);
        fs::remove_file(&path)?;
        fs::remove_file(&recent_file)?;
        fs::remove_file(&backups[0])?;
        fs::remove_dir(&backup_dir)?;
        fs::remove_dir(&test_dir)?;
        Ok(())
    }
}
