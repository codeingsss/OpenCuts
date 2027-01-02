use crate::{Editor, Event, bin::name, monitor::MonitorAudio, shortcuts::Action, skin::*};
use anyhow::ensure;
use eframe::egui::{self, Align, Button, Layout, RichText, vec2};
use opencuts_core::{Caption, Command, MediaKind, parse_srt};
use opencuts_media::Tools;
use opencuts_project::{save, save_srt};
use rfd::FileDialog;
use std::path::PathBuf;

impl Editor {
    pub(crate) fn return_home(&mut self, new_project: bool) {
        let recent = std::mem::take(&mut self.home.recent);
        let encoders = std::mem::take(&mut self.output.encoders);
        let shortcuts = std::mem::take(&mut self.shortcuts);
        *self = Self::default();
        self.home.recent = recent;
        self.output.encoders = encoders;
        self.shortcuts = shortcuts;
        if new_project {
            self.new_form();
        }
    }

    fn import(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let mut p = self.project.clone();
        self.task(ctx, move || {
            let tools = Tools::discover()?;
            for file in files {
                p = p.apply(Command::Append(tools.probe(&file)?))?;
            }
            Ok(Event::Edited(p))
        });
    }
    fn pick(&mut self, ctx: &egui::Context) {
        if let Some(files) = FileDialog::new().pick_files() {
            self.import(ctx, files);
        }
    }
    fn history(&mut self, forward: bool) {
        let (from, to) = if forward {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(p) = from.pop() {
            self.monitor
                .reset(self.monitor.position.min(p.duration().saturating_sub(1)));
            to.push(std::mem::replace(&mut self.project, p));
            self.dirty = true;
            self.autosave.changed();
            self.media.sync(&self.project);
            self.marker_draft = None;
            self.caption_draft = None;
            if self
                .lane
                .selected_marker
                .is_some_and(|at| !self.project.markers.iter().any(|marker| marker.at == at))
            {
                self.lane.selected_marker = None;
            }
            if self
                .lane
                .selected_caption
                .is_some_and(|at| !self.project.captions.iter().any(|caption| caption.at == at))
            {
                self.lane.selected_caption = None;
            }
        }
    }
    fn add_marker(&mut self) {
        let duration = self.project.duration();
        if duration == 0 {
            self.status = "마커를 넣으려면 먼저 미디어를 추가하세요.".into();
            return;
        }
        let at = self.monitor.position.min(duration - 1);
        if !self.project.markers.iter().any(|marker| marker.at == at) {
            self.edit(Command::AddMarker {
                at,
                label: format!("마커 {}", self.project.markers.len() + 1),
            });
        }
        if self.project.markers.iter().any(|marker| marker.at == at) {
            self.lane.selected_marker = Some(at);
            self.marker_draft = None;
            self.selection.clear();
        }
    }
    fn remove_selected_marker(&mut self) {
        if let Some(at) = self.lane.selected_marker {
            self.edit(Command::RemoveMarker { at });
            if !self.project.markers.iter().any(|marker| marker.at == at) {
                self.lane.selected_marker = None;
                self.marker_draft = None;
            }
        }
    }
    fn jump_marker(&mut self, forward: bool) {
        let anchor = self.lane.selected_marker.unwrap_or(self.monitor.position);
        let marker = if forward {
            self.project
                .markers
                .iter()
                .find(|marker| marker.at > anchor)
        } else {
            self.project
                .markers
                .iter()
                .rev()
                .find(|marker| marker.at < anchor)
        };
        if let Some(marker) = marker {
            self.lane.selected_marker = Some(marker.at);
            self.marker_draft = None;
            self.selection.clear();
            self.monitor
                .seek(marker.at.min(self.project.duration().saturating_sub(1)));
        }
    }
    fn add_caption(&mut self) {
        let at = self.monitor.position.min(self.project.duration());
        let end = at.saturating_add(2_000_000_000);
        if !self.project.captions.iter().any(|caption| caption.at == at) {
            self.edit(Command::AddCaption(Caption {
                at,
                end,
                text: "새 자막".into(),
            }));
        }
        if self.project.captions.iter().any(|caption| caption.at == at) {
            self.lane.selected_caption = Some(at);
            self.lane.selected_marker = None;
            self.caption_draft = None;
            self.selection.clear();
            self.monitor.seek(at);
        }
    }
    fn remove_selected_caption(&mut self) {
        if let Some(at) = self.lane.selected_caption {
            self.edit(Command::RemoveCaption { at });
            if !self.project.captions.iter().any(|caption| caption.at == at) {
                self.lane.selected_caption = None;
                self.caption_draft = None;
            }
        }
    }
    fn import_srt(&mut self, ctx: &egui::Context) {
        if let Some(path) = FileDialog::new().add_filter("SubRip", &["srt"]).pick_file() {
            let project = self.project.clone();
            self.task(ctx, move || {
                let input = std::fs::read_to_string(&path)?;
                let captions = parse_srt(&input)?;
                Ok(Event::Edited(
                    project.apply(Command::AddCaptions(captions))?,
                ))
            });
        }
    }
    fn export_srt(&mut self, ctx: &egui::Context) {
        if let Some(path) = FileDialog::new()
            .add_filter("SubRip", &["srt"])
            .set_file_name("captions.srt")
            .save_file()
        {
            let project = self.project.clone();
            self.task(ctx, move || {
                save_srt(&project, &path)?;
                Ok(Event::Info(format!("자막 저장 완료  {}", path.display())))
            });
        }
    }
    fn top(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_centered(|ui| {
            let new_requested = !self.renders.busy()
                && self.pending.is_none()
                && !self.output.open
                && self.shortcut_pressed(&ctx, Action::NewProject);
            let go_home = ui
                .add_enabled(
                    !self.renders.busy() && self.pending.is_none(),
                    Button::new("‹ 프로젝트"),
                )
                .clicked()
                || new_requested;
            if go_home
                && (!self.dirty
                    || rfd::MessageDialog::new()
                        .set_title("저장하지 않은 변경을 버리고 프로젝트 목록으로 돌아갈까요?")
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        == rfd::MessageDialogResult::Yes)
            {
                if self.dirty
                    && let Some((path, _)) = &self.home.current
                {
                    let path = path.clone();
                    let autosave = std::mem::take(&mut self.autosave);
                    self.task(&ctx, move || {
                        autosave.wait_and_dismiss(&path)?;
                        Ok(Event::GoHome(new_requested))
                    });
                } else {
                    self.return_home(new_requested);
                }
                ctx.request_repaint();
                return;
            }
            logo(ui);
            ui.label(RichText::new("OpenCuts").size(18.).strong());
            ui.add_space(6.);
            let open_requested = self.pending.is_none()
                && (ui
                    .add_enabled(
                        self.pending.is_none(),
                        Button::new(format!(
                            "\u{c5f4}\u{ae30}   {}",
                            self.shortcuts.binding(Action::Open).display()
                        )),
                    )
                    .clicked()
                    || self.shortcut_pressed(&ctx, Action::Open));
            if open_requested
                && (!self.dirty
                    || rfd::MessageDialog::new()
                        .set_title("저장하지 않은 편집을 버릴까요?")
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        == rfd::MessageDialogResult::Yes)
                && let Some(path) = FileDialog::new()
                    .add_filter("OpenCuts", &["ocproject"])
                    .pick_file()
            {
                if self.dirty
                    && let Some((old_path, _)) = &self.home.current
                {
                    let old_path = old_path.clone();
                    let autosave = std::mem::take(&mut self.autosave);
                    self.task(&ctx, move || {
                        autosave.wait_and_dismiss(&old_path)?;
                        crate::home::opened(path)
                    });
                } else {
                    self.launch_project(&ctx, path);
                }
            }
            if self.pending.is_none()
                && (ui
                    .add_enabled(
                        self.pending.is_none(),
                        Button::new(format!(
                            "\u{c800}\u{c7a5}   {}",
                            self.shortcuts.binding(Action::Save).display()
                        )),
                    )
                    .clicked()
                    || !self.output.open && self.shortcut_pressed(&ctx, Action::Save))
            {
                self.save_current(&ctx);
            }
            ui.menu_button("편집", |ui| {
                let ready = self.pending.is_none() && !self.output.open;
                let selected = ready && !self.selection.is_empty();
                if ui
                    .add_enabled(
                        selected,
                        Button::new(format!(
                            "잘라내기   {}",
                            self.shortcuts.binding(Action::Cut).display()
                        )),
                    )
                    .clicked()
                {
                    self.cut_selected();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        selected,
                        Button::new(format!(
                            "복사   {}",
                            self.shortcuts.binding(Action::Copy).display()
                        )),
                    )
                    .clicked()
                {
                    self.copy_selected();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        ready && self.clipboard.is_some(),
                        Button::new(format!(
                            "붙여넣기   {}",
                            self.shortcuts.binding(Action::Paste).display()
                        )),
                    )
                    .clicked()
                {
                    self.paste_clips();
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        ready && self.project.duration() > 0,
                        Button::new(format!(
                            "마커 추가   {}",
                            self.shortcuts.binding(Action::AddMarker).display()
                        )),
                    )
                    .clicked()
                {
                    self.add_marker();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        ready && self.lane.selected_marker.is_some(),
                        Button::new(format!(
                            "선택 마커 삭제   {}",
                            self.shortcuts.binding(Action::RemoveMarker).display()
                        )),
                    )
                    .clicked()
                {
                    self.remove_selected_marker();
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        ready,
                        Button::new(format!(
                            "자막 추가   {}",
                            self.shortcuts.binding(Action::AddCaption).display()
                        )),
                    )
                    .clicked()
                {
                    self.add_caption();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        ready && self.lane.selected_caption.is_some(),
                        Button::new(format!(
                            "선택 자막 삭제   {}",
                            self.shortcuts.binding(Action::RemoveCaption).display()
                        )),
                    )
                    .clicked()
                {
                    self.remove_selected_caption();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(ready, Button::new("SRT 자막 가져오기…"))
                    .clicked()
                {
                    self.import_srt(&ctx);
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        ready && !self.project.captions.is_empty(),
                        Button::new("SRT 자막 내보내기…"),
                    )
                    .clicked()
                {
                    self.export_srt(&ctx);
                    ui.close_menu();
                }
            });
            if self.pending.is_none()
                && (ui
                    .add_enabled(
                        self.pending.is_none(),
                        Button::new(format!(
                            "복사본 저장   {}",
                            self.shortcuts.binding(Action::SaveCopy).display()
                        )),
                    )
                    .clicked()
                    || !self.output.open && self.shortcut_pressed(&ctx, Action::SaveCopy))
                && let Some(path) = FileDialog::new()
                    .set_file_name("edit.ocproject")
                    .save_file()
            {
                let p = self.project.clone();
                self.task(&ctx, move || {
                    save(&p, &path)?;
                    crate::home::opened(path)
                });
            }
            let title = self.title.as_deref().unwrap_or("새 프로젝트");
            let center = ui.max_rect().center();
            if ui.available_width() > 570. {
                let text = if self.dirty {
                    format!("{title}  •")
                } else {
                    title.to_string()
                };
                let r = egui::Rect::from_center_size(center, vec2(220., 26.));
                ui.painter_at(r).text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(14.),
                    WHITE,
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.project.duration() > 0,
                        primary(&format!(
                            "\u{b0b4}\u{bcf4}\u{b0b4}\u{ae30}  {}",
                            self.shortcuts.binding(Action::Export).display()
                        ))
                        .min_size(vec2(126., 32.)),
                    )
                    .clicked()
                {
                    self.output.open = true;
                }
                ui.menu_button("작업 공간", |ui| {
                    if ui
                        .button(format!(
                            "단축키 설정…   {}",
                            self.shortcuts.binding(Action::ShortcutSettings).display()
                        ))
                        .clicked()
                    {
                        self.shortcuts_open = true;
                        ui.close_menu();
                    }
                    if ui
                        .selectable_label(
                            !self.hide_bin,
                            format!(
                                "미디어 패널   {}",
                                self.shortcuts.binding(Action::ToggleMediaPanel).display()
                            ),
                        )
                        .clicked()
                    {
                        self.hide_bin = !self.hide_bin;
                    }
                    if ui
                        .selectable_label(
                            !self.hide_inspector,
                            format!(
                                "속성 패널   {}",
                                self.shortcuts
                                    .binding(Action::ToggleInspectorPanel)
                                    .display()
                            ),
                        )
                        .clicked()
                    {
                        self.hide_inspector = !self.hide_inspector;
                    }
                    if ui
                        .selectable_label(
                            self.focus_mode,
                            format!(
                                "미리보기 집중 모드   {}",
                                self.shortcuts.binding(Action::FocusPreview).display()
                            ),
                        )
                        .clicked()
                    {
                        self.focus_mode = !self.focus_mode;
                        ui.close_menu();
                    }
                });
                if self.renders.busy() {
                    ui.spinner();
                }
            });
        });
    }
    fn inspector(&mut self, ui: &mut egui::Ui) {
        title(ui, "속성");
        ui.separator();
        if let Some(at) = self.lane.selected_caption {
            if let Some(caption) = self
                .project
                .captions
                .iter()
                .find(|caption| caption.at == at)
            {
                let original = caption.clone();
                if self.caption_draft.as_ref().map(|(time, _)| *time) != Some(at) {
                    self.caption_draft = Some((at, original.clone()));
                }
                ui.heading("자막");
                ui.colored_label(MINT, RichText::new(clock(at)).monospace());
                ui.add_space(8.);
                if let Some((_, draft)) = &mut self.caption_draft {
                    ui.label("내용");
                    ui.add_sized(
                        [ui.available_width(), 100.],
                        egui::TextEdit::multiline(&mut draft.text),
                    );
                    for (label, time) in [("시작", &mut draft.at), ("종료", &mut draft.end)] {
                        let mut seconds = *time as f64 / 1e9;
                        ui.horizontal(|ui| {
                            muted(ui, label);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut seconds)
                                            .range(0.0..=86_400.0)
                                            .speed(0.05)
                                            .suffix(" s")
                                            .max_decimals(3),
                                    )
                                    .changed()
                                {
                                    *time = (seconds * 1e9).round() as u64;
                                }
                            });
                        });
                    }
                }
                let changed = self
                    .caption_draft
                    .as_ref()
                    .is_some_and(|(_, draft)| *draft != original);
                if ui.add_enabled(changed, Button::new("자막 저장")).clicked()
                    && let Some((_, updated)) = &self.caption_draft
                {
                    let updated = updated.clone();
                    self.edit(Command::UpdateCaption {
                        from: at,
                        caption: updated.clone(),
                    });
                    if self.project.captions.iter().any(|item| item == &updated) {
                        self.lane.selected_caption = Some(updated.at);
                        self.caption_draft = None;
                    }
                }
                if ui.button("자막 삭제").clicked() {
                    self.remove_selected_caption();
                }
                return;
            }
            self.lane.selected_caption = None;
            self.caption_draft = None;
        }
        if let Some(at) = self.lane.selected_marker {
            if let Some(marker) = self.project.markers.iter().find(|marker| marker.at == at) {
                let original = marker.label.clone();
                if self.marker_draft.as_ref().map(|(time, _)| *time) != Some(at) {
                    self.marker_draft = Some((at, original.clone()));
                }
                ui.heading("타임라인 마커");
                ui.colored_label(MINT, RichText::new(clock(at)).monospace());
                ui.add_space(8.);
                ui.label("이름");
                if let Some((_, draft)) = &mut self.marker_draft {
                    ui.text_edit_singleline(draft);
                }
                let changed = self
                    .marker_draft
                    .as_ref()
                    .is_some_and(|(_, draft)| *draft != original);
                if ui.add_enabled(changed, Button::new("이름 저장")).clicked()
                    && let Some((_, label)) = &self.marker_draft
                {
                    self.edit(Command::RenameMarker {
                        at,
                        label: label.clone(),
                    });
                }
                if ui.button("마커 삭제").clicked() {
                    self.remove_selected_marker();
                }
                return;
            }
            self.lane.selected_marker = None;
            self.marker_draft = None;
        }
        if self.selection.len() > 1 {
            ui.heading(format!("{}개 클립 선택됨", self.selection.len()));
            muted(
                ui,
                "Shift+클릭은 범위, Ctrl+클릭은 개별 선택입니다. 빈 트랙을 드래그해 여러 클립을 선택할 수도 있습니다.",
            );
            muted(ui, "이동·복제·삭제는 선택한 클립 전체에 적용됩니다.");
            return;
        }
        if self.selection.is_empty() {
            muted(ui, "선택 없음");
            muted(ui, "타임라인의 클립을 클릭해 선택하세요.");
            return;
        }
        let i = self.selected;
        let Some(c) = self.project.clips.get(i).cloned() else {
            muted(ui, "프로젝트");
            ui.heading("새 프로젝트");
            muted(ui, "클립을 선택하면 편집할 수 있습니다.");
            ui.add_space(8.);
            for (key, value) in [
                ("화면 비율", "16 : 9"),
                ("모니터", "640 × 360"),
                ("시간 기준", "30 fps"),
            ] {
                ui.horizontal(|ui| {
                    muted(ui, key);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(value);
                    });
                });
            }
            return;
        };
        let ctx = ui.ctx().clone();
        ui.add(egui::Label::new(RichText::new(name(&c.path)).strong().size(14.)).truncate())
            .on_hover_text(c.path.display().to_string());
        muted(
            ui,
            format!(
                "{}   /   {:.3} s",
                c.codec.to_uppercase(),
                c.duration as f64 / 1e9
            ),
        );
        ui.add_space(5.);
        ui.horizontal(|ui| {
            for (index, tab) in ["영상", "오디오", "구간", "원본"].iter().enumerate() {
                ui.selectable_value(&mut self.tab, index, *tab);
            }
        });
        ui.separator();
        match self.tab {
            0 if c.kind == MediaKind::Audio => {
                muted(
                    ui,
                    "\u{c624}\u{b514}\u{c624} \u{c18c}\u{c2a4}\u{c758} \u{be44}\u{b514}\u{c624} \u{d2b8}\u{b79d}\u{c774} \u{c5c6}\u{c2b5}\u{b2c8}\u{b2e4}",
                );
            }
            0 => {
                let mut value = c.adjust;
                ui.horizontal(|ui| {
                    ui.strong("변형");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("초기화").clicked() {
                            value = opencuts_core::Adjust {
                                gain_db: value.gain_db,
                                mute: value.mute,
                                ..Default::default()
                            };
                        }
                    });
                });
                ui.add_space(6.);
                muted(ui, "크기");
                ui.horizontal(|ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() - 76.).max(64.);
                    ui.add(
                        egui::Slider::new(&mut value.scale, 1..=400)
                            .logarithmic(true)
                            .suffix("%"),
                    );
                });
                ui.add_space(4.);
                muted(ui, "위치");
                ui.horizontal(|ui| {
                    for (axis, v) in [("X  ", &mut value.x), ("Y  ", &mut value.y)] {
                        ui.add_sized(
                            [(ui.available_width() / 2.).max(72.), 28.],
                            egui::DragValue::new(v)
                                .range(-100..=100)
                                .prefix(axis)
                                .suffix("%"),
                        );
                    }
                });
                ui.horizontal(|ui| {
                    muted(ui, "회전");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_sized(
                            [108., 28.],
                            egui::DragValue::new(&mut value.rotation)
                                .range(-360..=360)
                                .suffix("°"),
                        );
                    });
                });
                ui.checkbox(&mut value.flip, "좌우 반전");
                ui.separator();
                muted(ui, "클립 길이");
                ui.colored_label(
                    MINT,
                    RichText::new(clock(c.end - c.start)).monospace().size(16.),
                );
                if value != c.adjust {
                    self.adjust(&ctx, i, value);
                }
            }
            2 => {
                let mut a = c.start as f64 / 1e9;
                let mut b = c.end as f64 / 1e9;
                let mut changed = false;
                for (label, v) in [("시작", &mut a), ("종료", &mut b)] {
                    ui.horizontal(|ui| {
                        muted(ui, label);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    [120., 29.],
                                    egui::DragValue::new(v)
                                        .speed(0.01)
                                        .suffix(" s")
                                        .max_decimals(6),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                    });
                }
                ui.horizontal(|ui| {
                    if changed {
                        self.edit(Command::Trim {
                            index: i,
                            start: (a * 1e9).round() as u64,
                            end: (b * 1e9).round() as u64,
                            timeline_start: self.project.clip_start(i).unwrap_or_default(),
                        });
                    }
                    muted(ui, "길이");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.colored_label(MINT, RichText::new(clock(c.end - c.start)).monospace());
                    });
                });
                ui.separator();
                let w = (ui.available_width() - 7.) / 2.;
                ui.horizontal(|ui| {
                    for (label, to) in [
                        ("왼쪽 이동", i.checked_sub(1)),
                        (
                            "오른쪽 이동",
                            Some(i + 1).filter(|v| *v < self.project.clips.len()),
                        ),
                    ] {
                        if ui
                            .add_enabled(to.is_some(), Button::new(label).min_size(vec2(w, 30.)))
                            .clicked()
                            && let Some(to) = to
                        {
                            self.edit(Command::Move { index: i, to });
                            self.monitor
                                .reset(self.project.clip_start(to).unwrap_or_default());
                        }
                    }
                });
                if ui
                    .add_sized(
                        [ui.available_width(), 30.],
                        Button::new("재생 헤드에서 분할"),
                    )
                    .clicked()
                {
                    self.split();
                }
            }
            1 => {
                if !c.audio.is_empty() {
                    let mut clip_value = c.adjust;
                    muted(ui, "\u{c804}\u{ccb4} \u{c624}\u{b514}\u{c624}");
                    ui.add(egui::Slider::new(&mut clip_value.gain_db, -90..=24).suffix(" dB"));
                    ui.checkbox(
                        &mut clip_value.mute,
                        "\u{c804}\u{ccb4} \u{c74c}\u{c18c}\u{ac70}",
                    );
                    if clip_value != c.adjust {
                        self.adjust(&ctx, i, clip_value);
                    }
                    ui.separator();
                    muted(ui, "\u{c18c}\u{c2a4} \u{c2a4}\u{d2b8}\u{b9bc}");
                    let mut audio_action = None;
                    let old_track = self.monitor.audio;
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            for (track, name) in c.audio.iter().enumerate() {
                                let mut value =
                                    c.audio_edits.get(track).copied().unwrap_or_default();
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.radio_value(
                                            &mut self.monitor.audio,
                                            MonitorAudio::Stream(track),
                                            format!("{}  {name}", track + 1),
                                        );
                                        ui.checkbox(&mut value.mute, "\u{c74c}\u{c18c}\u{ac70}");
                                    });
                                    let gain_changed = ui
                                        .add(
                                            egui::Slider::new(&mut value.gain_db, -90..=24)
                                                .suffix(" dB"),
                                        )
                                        .changed();
                                    let pan_changed = ui
                                        .add(
                                            egui::Slider::new(&mut value.pan, -100..=100)
                                                .text("Pan"),
                                        )
                                        .changed();
                                    if gain_changed
                                        || pan_changed
                                        || value
                                            != c.audio_edits.get(track).copied().unwrap_or_default()
                                    {
                                        audio_action = Some(Command::AudioAdjust {
                                            index: i,
                                            track,
                                            value,
                                        });
                                    }
                                });
                            }
                        });
                    if let Some(command) = audio_action {
                        self.edit(command);
                        self.monitor.seek(self.monitor.position);
                    } else if old_track != self.monitor.audio {
                        self.monitor.seek(self.monitor.position);
                    }
                } else {
                    muted(
                        ui,
                        "\u{c624}\u{b514}\u{c624} \u{c2a4}\u{d2b8}\u{b9bc} \u{c5c6}\u{c74c}",
                    );
                }
            }
            _ => {
                ui.label(c.path.to_string_lossy());
                if ui.button("원본 파일 다시 연결").clicked()
                    && let Some(path) = FileDialog::new().pick_file()
                {
                    let p = self.project.clone();
                    self.task(&ctx, move || {
                        let source = Tools::discover()?.probe(&path)?;
                        Ok(Event::Edited(
                            p.apply(Command::Relink { index: i, source })?,
                        ))
                    });
                }
                if ui.button("외부 플레이어로 재생").clicked() {
                    self.task(&ctx, move || {
                        ensure!(
                            Tools::discover()?.play(&c)?.wait()?.success(),
                            "Playback failed"
                        );
                        Ok(Event::Info("재생 종료".into()))
                    });
                }
            }
        }
    }
    fn split_target(&self) -> Option<(usize, u64)> {
        let index = if self.selection.contains(&self.selected) {
            self.selected
        } else {
            self.project.locate(self.monitor.position)?.0
        };
        let clip = self.project.clips.get(index)?;
        let position = self.project.clip_start(index)?;
        let offset = self.monitor.position.checked_sub(position)?;
        (offset > 0 && offset < clip.end - clip.start).then_some((index, clip.start + offset))
    }
    fn split(&mut self) {
        if let Some((index, at)) = self.split_target() {
            self.edit(Command::Split { index, at });
            self.selected = index;
            self.selection = vec![index];
        }
    }
    fn split_all(&mut self) {
        let starts = self.project.clip_starts();
        let targets = self
            .project
            .clips
            .iter()
            .enumerate()
            .filter_map(|(index, clip)| {
                let start = starts[index];
                (start < self.monitor.position
                    && self.monitor.position < start.saturating_add(clip.end - clip.start))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        if targets.is_empty() {
            return;
        }
        let old_len = self.project.clips.len();
        self.edit(Command::SplitAllAt {
            at: self.monitor.position,
        });
        if self.project.clips.len() == old_len + targets.len() {
            self.selection = targets
                .iter()
                .enumerate()
                .map(|(offset, index)| index + offset + 1)
                .collect();
            self.selected = self.selection.last().copied().unwrap_or(0);
        }
    }
    fn ripple_trim(&mut self, trim_before: bool) {
        if let Some((index, _)) = self.split_target() {
            self.edit(Command::RippleTrim {
                index,
                at: self.monitor.position,
                trim_before,
            });
        }
    }
    fn remove_selected(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let fallback = *self.selection.iter().min().unwrap_or(&0);
        let mut indices = self.selection.clone();
        indices.sort_unstable();
        indices.dedup();
        self.edit(Command::RemoveMany(indices));
        if !self.project.clips.is_empty() {
            self.selected = fallback.min(self.project.clips.len() - 1);
            self.selection = vec![self.selected];
        } else {
            self.selected = 0;
            self.selection.clear();
        }
    }
    fn ripple_selected(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let fallback = *self.selection.iter().min().unwrap_or(&0);
        let old_len = self.project.clips.len();
        self.edit(Command::RippleRemove(self.selection.clone()));
        if self.project.clips.len() < old_len {
            if self.project.clips.is_empty() {
                self.selected = 0;
                self.selection.clear();
            } else {
                self.selected = fallback.min(self.project.clips.len() - 1);
                self.selection = vec![self.selected];
            }
        }
    }
    fn adjust_selected(
        &mut self,
        mut change: impl FnMut(opencuts_core::Adjust) -> opencuts_core::Adjust,
    ) {
        let adjustments = self
            .selection
            .iter()
            .filter_map(|index| {
                self.project
                    .clips
                    .get(*index)
                    .map(|clip| (*index, change(clip.adjust)))
            })
            .collect::<Vec<_>>();
        if !adjustments.is_empty() {
            self.edit(Command::AdjustMany(adjustments));
        }
    }
    fn copy_selected(&mut self) {
        let mut copied = self
            .selection
            .iter()
            .filter_map(|index| {
                let mut clip = self.project.clips.get(*index)?.clone();
                clip.timeline_start = self.project.clip_start(*index);
                Some(clip)
            })
            .collect::<Vec<_>>();
        copied.sort_by_key(|clip| (clip.timeline_start.unwrap_or_default(), clip.track));
        if !copied.is_empty() {
            self.clipboard = Some(copied);
        }
    }
    fn cut_selected(&mut self) {
        if !self.selection.is_empty() {
            self.copy_selected();
            self.remove_selected();
        }
    }
    fn paste_clips(&mut self) {
        let Some(clips) = self.clipboard.clone() else {
            self.status = "복사한 클립이 없습니다.".into();
            return;
        };
        let first = self.project.clips.len();
        self.edit(Command::PasteMany {
            clips,
            start: self.monitor.position,
        });
        if self.project.clips.len() > first {
            self.selection = (first..self.project.clips.len()).collect();
            self.selected = self.selection.last().copied().unwrap_or(first);
        }
    }
    fn transport(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.project.clips.is_empty();
        let keys = !ui.ctx().wants_keyboard_input() && ui.is_enabled() && !self.output.open;
        if keys && ui.input(|i| self.shortcuts.matches(Action::Undo, i)) {
            self.history(false);
        }
        if keys && ui.input(|i| self.shortcuts.matches(Action::Redo, i)) {
            self.history(true);
        }
        ui.horizontal(|ui| {
            title(ui, "타임라인");
            if symbol(
                ui,
                "undo",
                &format!("Undo   {}", self.shortcuts.binding(Action::Undo).display()),
                !self.undo.is_empty(),
            ) {
                self.history(false);
            }
            if symbol(
                ui,
                "redo",
                &format!("Redo   {}", self.shortcuts.binding(Action::Redo).display()),
                !self.redo.is_empty(),
            ) {
                self.history(true);
            }
            ui.separator();
            let cut = self.split_target().is_some();
            if symbol(
                ui,
                "cut",
                &format!(
                    "Split   {}",
                    self.shortcuts.binding(Action::Split).display()
                ),
                cut,
            ) || keys && ui.input(|i| self.shortcuts.matches(Action::Split, i))
            {
                self.split();
            }
            let starts = self.project.clip_starts();
            let cut_all = self.project.clips.iter().zip(starts).any(|(clip, start)| {
                start < self.monitor.position
                    && self.monitor.position < start.saturating_add(clip.end - clip.start)
            });
            if symbol(
                ui,
                "cutall",
                &format!(
                    "Split all tracks   {}",
                    self.shortcuts.binding(Action::SplitAll).display()
                ),
                cut_all,
            ) || cut_all && keys && ui.input(|i| self.shortcuts.matches(Action::SplitAll, i))
            {
                self.split_all();
            }
            for (label, action, trim_before) in [
                ("Q", Action::RippleTrimLeft, true),
                ("W", Action::RippleTrimRight, false),
            ] {
                let clicked = ui
                    .add_enabled(cut, Button::new(label).min_size(vec2(25., 25.)))
                    .on_hover_text(format!(
                        "리플 트림   {}",
                        self.shortcuts.binding(action).display()
                    ))
                    .clicked();
                if clicked || cut && keys && ui.input(|i| self.shortcuts.matches(action, i)) {
                    self.ripple_trim(trim_before);
                }
            }
            let i = self.selected;
            if symbol(
                ui,
                "copy",
                &format!(
                    "Duplicate   {}",
                    self.shortcuts.binding(Action::Duplicate).display()
                ),
                enabled,
            ) || enabled && keys && ui.input(|i| self.shortcuts.matches(Action::Duplicate, i))
            {
                if self.selection.len() > 1 {
                    let first = self.project.clips.len();
                    self.edit(Command::DuplicateMany(self.selection.clone()));
                    self.selection = (first..self.project.clips.len()).collect();
                    self.selected = self.selection.last().copied().unwrap_or(i);
                } else {
                    self.edit(Command::Duplicate(i));
                    self.selected = (i + 1).min(self.project.clips.len().saturating_sub(1));
                    self.selection = vec![self.selected];
                }
                self.monitor
                    .reset(self.project.clip_start(self.selected).unwrap_or_default());
            }
            if symbol(
                ui,
                "trash",
                &format!(
                    "Delete   {}",
                    self.shortcuts.binding(Action::Delete).display()
                ),
                enabled,
            ) || enabled && keys && ui.input(|i| self.shortcuts.matches(Action::Delete, i))
            {
                self.remove_selected();
            }
            if symbol(
                ui,
                "ripple",
                &format!(
                    "Delete and close gap   {}",
                    self.shortcuts.binding(Action::RippleDelete).display()
                ),
                enabled && !self.selection.is_empty(),
            ) || enabled
                && !self.selection.is_empty()
                && keys
                && ui.input(|i| self.shortcuts.matches(Action::RippleDelete, i))
            {
                self.ripple_selected();
            }
            ui.separator();
            muted(
                ui,
                format!(
                    "클립 {}개 · 선택 {}개",
                    self.project.clips.len(),
                    self.selection.len()
                ),
            );
            if ui
                .add_enabled(self.project.duration() > 0, Button::new("마커 +"))
                .on_hover_text(format!(
                    "재생 헤드에 마커 추가   {}",
                    self.shortcuts.binding(Action::AddMarker).display()
                ))
                .clicked()
            {
                self.add_marker();
            }
            if ui
                .button("자막 +")
                .on_hover_text(format!(
                    "재생 헤드에 자막 추가   {}",
                    self.shortcuts.binding(Action::AddCaption).display()
                ))
                .clicked()
            {
                self.add_caption();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.lane.controls(ui, &self.shortcuts);
            });
        });
        ui.separator();
        if let Some(cmd) = self.lane.draw(
            ui,
            &self.project,
            &mut self.selected,
            &mut self.selection,
            &mut self.monitor,
            &self.media,
        ) {
            let moved_marker = match &cmd {
                Command::MoveMarker { from, to } => Some((*from, *to)),
                _ => None,
            };
            let moved_caption = match &cmd {
                Command::UpdateCaption { from, caption } => Some((*from, caption.at)),
                _ => None,
            };
            let to = if let Command::Move { to, .. } = &cmd {
                Some(*to)
            } else {
                None
            };
            self.edit(cmd);
            if let Some((from, to)) = moved_marker {
                self.lane.selected_marker = Some(
                    if self.project.markers.iter().any(|marker| marker.at == to) {
                        to
                    } else {
                        from
                    },
                );
                self.marker_draft = None;
            }
            if let Some((from, to)) = moved_caption {
                self.lane.selected_caption = Some(
                    if self.project.captions.iter().any(|caption| caption.at == to) {
                        to
                    } else {
                        from
                    },
                );
                self.caption_draft = None;
            }
            if let Some(to) = to {
                self.monitor
                    .reset(self.project.clip_start(to).unwrap_or_default());
            }
        }
    }
    pub fn workspace(&mut self, ctx: &egui::Context) {
        self.media.update(ctx);
        let busy = self.pending.is_some() || self.output.open;
        if !busy && self.shortcut_pressed(ctx, Action::SelectAll) {
            self.selection = (0..self.project.clips.len()).collect();
            if let Some(last) = self.selection.last() {
                self.selected = *last;
            }
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::ClearSelection) {
            self.lane.clear_selection(&mut self.selection);
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::AddMarker) {
            self.add_marker();
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::RemoveMarker) {
            self.remove_selected_marker();
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::AddCaption) {
            self.add_caption();
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::RemoveCaption) {
            self.remove_selected_caption();
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::PreviousMarker) {
            self.jump_marker(false);
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::NextMarker) {
            self.jump_marker(true);
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::PreviousClip) {
            self.lane.select_neighbor(
                &self.project,
                &mut self.selected,
                &mut self.selection,
                self.monitor.position,
                false,
            );
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::NextClip) {
            self.lane.select_neighbor(
                &self.project,
                &mut self.selected,
                &mut self.selection,
                self.monitor.position,
                true,
            );
        }
        if !busy
            && !self.shortcuts_open
            && self.shortcut_pressed(ctx, Action::ExtendSelectionPrevious)
        {
            self.lane.extend_to_neighbor(
                &self.project,
                &mut self.selected,
                &mut self.selection,
                self.monitor.position,
                false,
            );
        }
        if !busy && !self.shortcuts_open && self.shortcut_pressed(ctx, Action::ExtendSelectionNext)
        {
            self.lane.extend_to_neighbor(
                &self.project,
                &mut self.selected,
                &mut self.selection,
                self.monitor.position,
                true,
            );
        }
        if !busy && self.shortcut_pressed(ctx, Action::Copy) {
            self.copy_selected();
        }
        if !busy && self.shortcut_pressed(ctx, Action::Cut) {
            self.cut_selected();
        }
        if !busy && self.shortcut_pressed(ctx, Action::Paste) {
            self.paste_clips();
        }
        if !busy && self.shortcut_pressed(ctx, Action::Import) {
            self.pick(ctx);
        }
        if !busy && self.project.duration() > 0 && self.shortcut_pressed(ctx, Action::Export) {
            self.output.open = true;
        }
        if !busy && self.shortcut_pressed(ctx, Action::ToggleMediaPanel) {
            self.hide_bin = !self.hide_bin;
        }
        if !busy && self.shortcut_pressed(ctx, Action::ToggleInspectorPanel) {
            self.hide_inspector = !self.hide_inspector;
        }
        if !busy && self.shortcut_pressed(ctx, Action::ShortcutSettings) {
            self.shortcuts_open = !self.shortcuts_open;
        }
        if (self.renders.busy() || !self.renders.results_empty())
            && self.shortcut_pressed(ctx, Action::RenderQueue)
        {
            self.jobs_open = !self.jobs_open;
        }
        if !busy && !ctx.wants_keyboard_input() {
            let selected_track = self
                .selection
                .contains(&self.selected)
                .then(|| self.project.clips.get(self.selected).map(|clip| clip.track))
                .flatten();
            if let Some(track) = selected_track {
                if self.shortcut_pressed(ctx, Action::ToggleTrackLock) {
                    let mut state = self.project.tracks[track as usize];
                    state.locked = !state.locked;
                    self.edit(Command::SetTrackState { track, state });
                }
                if self.shortcut_pressed(ctx, Action::ToggleTrackVisibility) {
                    let mut state = self.project.tracks[track as usize];
                    state.visible = !state.visible;
                    self.edit(Command::SetTrackState { track, state });
                }
            }
            if let MonitorAudio::Stream(track) = self.monitor.audio
                && self
                    .project
                    .clips
                    .iter()
                    .any(|clip| clip.audio.len() > track)
            {
                if self.shortcut_pressed(ctx, Action::ToggleAudioTrackMute) {
                    let mut state = self
                        .project
                        .audio_tracks
                        .get(track)
                        .copied()
                        .unwrap_or_default();
                    state.mute = !state.mute;
                    self.edit(Command::SetAudioTrackState { track, state });
                }
                if self.shortcut_pressed(ctx, Action::ToggleAudioTrackSolo) {
                    let mut state = self
                        .project
                        .audio_tracks
                        .get(track)
                        .copied()
                        .unwrap_or_default();
                    state.solo = !state.solo;
                    self.edit(Command::SetAudioTrackState { track, state });
                }
            }
            if self.shortcut_pressed(ctx, Action::ToggleMute) && !self.selection.is_empty() {
                let mute = self
                    .selection
                    .iter()
                    .filter_map(|index| self.project.clips.get(*index))
                    .any(|clip| !clip.adjust.mute);
                self.adjust_selected(|mut adjust| {
                    adjust.mute = mute;
                    adjust
                });
            }
            if self.shortcut_pressed(ctx, Action::Rotate90) && !self.selection.is_empty() {
                self.adjust_selected(|mut adjust| {
                    adjust.rotation = (adjust.rotation + 90).rem_euclid(360);
                    adjust
                });
            }
            if self.shortcut_pressed(ctx, Action::TimelineStart) {
                self.monitor.seek(0);
            }
            if self.shortcut_pressed(ctx, Action::TimelineEnd) {
                self.monitor.seek(self.project.duration().saturating_sub(1));
            }
            if self.shortcut_pressed(ctx, Action::FocusPreview) {
                self.focus_mode = !self.focus_mode;
            }
            if self.shortcut_pressed(ctx, Action::Escape) {
                self.focus_mode = false;
            }
        }
        if !busy {
            let files = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>()
            });
            if !files.is_empty() {
                self.import(ctx, files);
            }
        }
        egui::TopBottomPanel::top("menu")
            .exact_height(52.)
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(15, 0))
                    .fill(PANEL),
            )
            .show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| self.top(ui));
            });
        if self.shortcuts_open {
            self.shortcuts.window(ctx, &mut self.shortcuts_open);
        }
        egui::TopBottomPanel::bottom("status")
            .exact_height(29.)
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(14, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if busy {
                        ui.spinner();
                    }
                    if (self.renders.busy() || !self.renders.results_empty())
                        && ui
                            .button(format!(
                                "렌더 대기열   {}",
                                self.shortcuts.binding(Action::RenderQueue).display()
                            ))
                            .clicked()
                    {
                        self.jobs_open = !self.jobs_open;
                    }
                    let status = match self.status.as_str() {
                        "Working..." => "작업 중",
                        "Codec tools ready" => "코덱 준비됨",
                        other => other,
                    };
                    ui.add(
                        egui::Label::new(RichText::new(status).size(12.).color(MUTED)).truncate(),
                    )
                    .on_hover_text(&self.status);
                });
            });
        if self.jobs_open {
            egui::Window::new("렌더 대기열")
                .open(&mut self.jobs_open)
                .default_width(500.)
                .vscroll(true)
                .show(ctx, |ui| self.renders.draw(ui));
        }
        if self.focus_mode {
            egui::CentralPanel::default()
                .frame(card().outer_margin(6))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        self.monitor
                            .show(ui, &self.project, &mut self.selected, &self.shortcuts)
                    });
                });
            return;
        }
        egui::TopBottomPanel::bottom("workspace_tracks")
            .resizable(true)
            .default_height((ctx.screen_rect().height() * 0.45).clamp(340., 510.))
            .height_range(
                (ctx.screen_rect().height() * 0.415).max(340.)
                    ..=(ctx.screen_rect().height() * 0.55).max(360.),
            )
            .frame(card().outer_margin(egui::Margin::symmetric(7, 4)))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| self.transport(ui));
            });

        if !self.hide_bin {
            egui::SidePanel::left("workspace_bin")
                .resizable(true)
                .default_width((ctx.screen_rect().width() * 0.32).clamp(270., 500.))
                .width_range(250. ..=500.)
                .frame(card().outer_margin(egui::Margin::symmetric(6, 3)))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal(|ui| {
                            title(ui, "미디어");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(primary("＋ 가져오기")).clicked() {
                                    self.pick(ctx);
                                }
                            });
                        });
                        ui.separator();
                        if let Some(clip) = self.media.draw(ui, &self.project, self.selected) {
                            self.edit(Command::Append(clip));
                        }
                    });
                });
        }
        if ui_take_import(ctx) && !busy {
            self.pick(ctx);
        }
        if !self.hide_inspector {
            egui::SidePanel::right("workspace_inspector")
                .resizable(true)
                .default_width((ctx.screen_rect().width() * 0.29).clamp(260., 460.))
                .width_range(245. ..=460.)
                .frame(card().outer_margin(egui::Margin::symmetric(6, 3)))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui));
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(card().outer_margin(egui::Margin::symmetric(0, 3)))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    self.monitor
                        .show(ui, &self.project, &mut self.selected, &self.shortcuts)
                });
            });
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use eframe::egui::{Event, Key, Modifiers, Pos2, RawInput, Rect};
    use opencuts_core::{Adjust, Clip, Marker, Project};

    #[test]
    fn caption_shortcuts_add_and_remove_from_project() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        editor.monitor.position = 500_000_000;
        let press = |editor: &mut Editor, shift| {
            let modifiers = Modifiers {
                ctrl: true,
                command: true,
                shift,
                ..Default::default()
            };
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                    modifiers,
                    events: vec![Event::Key {
                        key: Key::T,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| editor.workspace(ctx),
            );
        };
        press(&mut editor, false);
        assert_eq!(editor.project.captions.len(), 1);
        assert_eq!(editor.project.captions[0].at, 0);
        assert_eq!(editor.lane.selected_caption, Some(0));
        press(&mut editor, true);
        assert!(editor.project.captions.is_empty());
        assert_eq!(editor.undo.len(), 2);
    }

    #[test]
    fn keyboard_selection_expands_and_clears_in_the_editor() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        let clip = |timeline_start| Clip {
            timeline_start: Some(timeline_start),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        editor.project = Project {
            clips: vec![clip(0), clip(1_000_000_000), clip(2_000_000_000)],
            ..Default::default()
        };
        editor.selected = 0;
        editor.selection = vec![0];
        editor.monitor.position = 17;
        let press = |editor: &mut Editor, key, shift, alt| {
            let modifiers = Modifiers {
                ctrl: true,
                command: true,
                shift,
                alt,
                ..Default::default()
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                modifiers,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.workspace(ctx));
        };
        press(&mut editor, Key::ArrowRight, false, true);
        assert_eq!(editor.selection, [0, 1]);
        press(&mut editor, Key::ArrowRight, false, true);
        assert_eq!(editor.selection, [0, 1, 2]);
        press(&mut editor, Key::ArrowLeft, false, true);
        assert_eq!(editor.selection, [0, 1]);
        press(&mut editor, Key::A, true, false);
        assert!(editor.selection.is_empty());
        assert_eq!(editor.monitor.position, 17);
        assert!(editor.undo.is_empty());
    }

    #[test]
    fn workspace_shortcuts_open_project_form_and_toggle_panels() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        editor.home.active = true;
        let modifiers = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let press = |editor: &mut Editor, key| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                modifiers,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.workspace(ctx));
        };
        press(&mut editor, Key::Num1);
        assert!(editor.hide_bin);
        press(&mut editor, Key::Num2);
        assert!(editor.hide_inspector);
        press(&mut editor, Key::N);
        assert!(!editor.home.active);
    }

    #[test]
    fn selected_track_shortcuts_change_project_state() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        editor.home.active = true;
        editor.project = Project {
            clips: vec![Clip {
                timeline_start: Some(0),
                track: 1,
                kind: MediaKind::Video,
                path: std::env::current_exe().expect("test executable"),
                start: 0,
                end: 1_000_000_000,
                duration: 1_000_000_000,
                codec: "fixture".into(),
                audio: vec!["Mix".into(), "Mic".into()],
                audio_edits: vec![],
                adjust: Adjust::default(),
            }],
            ..Default::default()
        };
        editor.selection = vec![0];
        editor.monitor.audio = MonitorAudio::Stream(1);
        let press = |editor: &mut Editor, key, shift, alt| {
            let modifiers = Modifiers {
                ctrl: true,
                command: true,
                shift,
                alt,
                ..Default::default()
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                modifiers,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.workspace(ctx));
        };
        press(&mut editor, Key::L, false, false);
        assert!(editor.project.tracks[1].locked);
        press(&mut editor, Key::H, true, false);
        assert!(!editor.project.tracks[1].visible);
        press(&mut editor, Key::M, false, true);
        assert!(editor.project.audio_tracks[1].mute);
        press(&mut editor, Key::S, false, true);
        assert!(editor.project.audio_tracks[1].solo);
        assert_eq!(editor.undo.len(), 4);
    }

    #[test]
    fn alt_arrows_select_adjacent_clip_without_seeking() {
        let ctx = egui::Context::default();
        let clip = |start| Clip {
            timeline_start: Some(start),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let mut editor = Editor::default();
        editor.home.active = true;
        editor.project.clips = vec![clip(2_000_000_000), clip(0), clip(1_000_000_000)];
        editor.selected = 1;
        editor.selection = vec![1];
        editor.monitor.seek(350_000_000);
        let press = |editor: &mut Editor, key| {
            let modifiers = Modifiers {
                alt: true,
                ..Default::default()
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                modifiers,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.workspace(ctx));
        };
        press(&mut editor, Key::ArrowRight);
        assert_eq!(editor.selection, [2]);
        assert_eq!(editor.monitor.position, 350_000_000);
        press(&mut editor, Key::ArrowLeft);
        assert_eq!(editor.selection, [1]);
        assert_eq!(editor.undo.len(), 0);
    }

    #[test]
    fn marker_shortcuts_save_reopen_and_undo() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        editor.home.active = true;
        editor.project.clips.push(Clip {
            timeline_start: Some(0),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 3_000_000_000,
            duration: 3_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        });
        editor.selection = vec![0];
        let press = |editor: &mut Editor, key, ctrl, shift, alt| {
            let modifiers = Modifiers {
                ctrl,
                command: ctrl,
                shift,
                alt,
                ..Default::default()
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                modifiers,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.workspace(ctx));
        };
        editor.monitor.seek(1_000_000_000);
        press(&mut editor, Key::M, true, false, false);
        assert_eq!(editor.project.markers[0].at, 1_000_000_000);
        assert_eq!(editor.lane.selected_marker, Some(1_000_000_000));
        assert!(editor.selection.is_empty());
        editor.monitor.seek(2_000_000_000);
        press(&mut editor, Key::M, true, false, false);
        assert_eq!(editor.project.markers.len(), 2);
        press(&mut editor, Key::ArrowLeft, false, true, true);
        assert_eq!(editor.lane.selected_marker, Some(1_000_000_000));
        assert_eq!(editor.monitor.position, 1_000_000_000);
        press(&mut editor, Key::ArrowRight, false, true, true);
        assert_eq!(editor.lane.selected_marker, Some(2_000_000_000));
        let folder = tempfile::tempdir().expect("temporary project folder");
        let path = folder.path().join("markers.ocproject");
        save(&editor.project, &path).expect("save project");
        let reopened = opencuts_project::load(&path).expect("reopen project");
        assert_eq!(reopened.markers, editor.project.markers);
        press(&mut editor, Key::M, true, true, false);
        assert_eq!(editor.project.markers.len(), 1);
        editor.history(false);
        assert_eq!(editor.project.markers.len(), 2);
        assert_eq!(editor.undo.len(), 2);
    }

    #[test]
    fn marker_inspector_save_button_renames_project_marker() {
        let ctx = egui::Context::default();
        crate::skin::apply(&ctx);
        let mut editor = Editor::default();
        editor.home.active = true;
        editor.project.markers = vec![Marker {
            at: 1_000_000_000,
            label: "기존 이름".into(),
        }];
        editor.lane.selected_marker = Some(1_000_000_000);
        editor.marker_draft = Some((1_000_000_000, "새 이름".into()));
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| editor.workspace(ctx),
            );
        };
        let pos = Pos2::new(1073., 221.);
        frame(vec![]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(editor.project.markers[0].label, "새 이름");
        assert_eq!(editor.undo.len(), 1);
    }

    #[test]
    fn caption_inspector_save_button_updates_project_caption() {
        let ctx = egui::Context::default();
        crate::skin::apply(&ctx);
        let mut editor = Editor::default();
        editor.home.active = true;
        let original = Caption {
            at: 500_000_000,
            end: 1_500_000_000,
            text: "이전 자막".into(),
        };
        editor.project.captions = vec![original.clone()];
        editor.lane.selected_caption = Some(original.at);
        editor.caption_draft = Some((
            original.at,
            Caption {
                text: "새 자막".into(),
                ..original
            },
        ));
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| editor.workspace(ctx),
            );
        };
        let pos = Pos2::new(1080., 370.);
        frame(vec![]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(editor.project.captions[0].text, "새 자막");
        assert_eq!(editor.undo.len(), 1);
    }

    #[test]
    fn marker_toolbar_button_adds_a_real_project_marker() {
        let ctx = egui::Context::default();
        crate::skin::apply(&ctx);
        let mut editor = Editor::default();
        editor.home.active = true;
        editor.project.clips.push(Clip {
            timeline_start: Some(0),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 3_000_000_000,
            duration: 3_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        });
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| editor.workspace(ctx),
            );
        };
        let pos = Pos2::new(570., 496.);
        frame(vec![]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(editor.project.markers.len(), 1);
        assert_eq!(editor.undo.len(), 1);
    }
}
fn ui_take_import(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| {
        d.remove_temp::<bool>("import_media".into())
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod split_tests {
    use super::*;
    use opencuts_core::{Adjust, Clip, Project};

    #[test]
    fn selected_lower_track_wins_over_topmost_clip_for_single_split() {
        let mut editor = Editor::default();
        let source = std::env::current_exe().expect("test executable");
        let clip = |track| Clip {
            timeline_start: Some(0),
            track,
            kind: MediaKind::Video,
            path: source.clone(),
            start: 0,
            end: 3_000_000_000,
            duration: 3_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        editor.project = Project {
            clips: vec![clip(0), clip(1)],
            ..Default::default()
        };
        editor.monitor.position = 1_000_000_000;
        editor.selected = 0;
        editor.selection = vec![0];
        assert_eq!(
            editor.project.locate(editor.monitor.position).map(|v| v.0),
            Some(1)
        );
        assert_eq!(editor.split_target(), Some((0, 1_000_000_000)));
        editor.split();
        assert_eq!(editor.project.clips.len(), 3);
        assert_eq!(editor.project.clips[0].end, 1_000_000_000);
        assert_eq!(editor.project.clips[1].start, 1_000_000_000);
        assert_eq!(editor.project.clips[2].track, 1);
    }
}
