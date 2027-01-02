#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod autosave;
mod bin;
mod home;
mod monitor;
mod output;
mod queue;
mod shortcuts;
mod skin;
mod timeline;
#[cfg(feature = "ui-check")]
mod visual;
mod workspace;
use anyhow::Result;
use eframe::egui;
use opencuts_core::{Command, Project};
use opencuts_media::Tools;
use std::path::PathBuf;

use std::sync::mpsc::{self, Receiver, TryRecvError};

struct OpenedProject {
    project: Project,
    path: PathBuf,
    bytes: Vec<u8>,
    recent: Vec<PathBuf>,
    recovery: Option<Project>,
    recovery_warning: Option<String>,
}
enum Event {
    Open(Box<OpenedProject>),
    Edited(Project),
    Info(String),
    Ready(Vec<String>, Vec<PathBuf>),
    Saved(PathBuf, Vec<u8>),
    GoHome(bool),
    CloseAfterDiscard,
}
#[derive(Default)]
struct Editor {
    #[cfg(feature = "ui-check")]
    capture: visual::Capture,
    project: Project,
    home: home::Home,
    selected: usize,
    selection: Vec<usize>,
    clipboard: Option<Vec<opencuts_core::Clip>>,
    monitor: monitor::Monitor,
    lane: timeline::Timeline,
    startup: Option<std::path::PathBuf>,
    pending: Option<Receiver<Result<Event>>>,
    status: String,
    undo: Vec<Project>,
    redo: Vec<Project>,
    output: output::Panel,
    renders: queue::Queue,
    dirty: bool,
    autosave: autosave::Autosave,
    recovery_offer: Option<Project>,
    close_after_discard: bool,
    inspector_drag: Option<usize>,
    hide_bin: bool,
    hide_inspector: bool,
    focus_mode: bool,
    media: bin::Bin,
    tab: usize,
    title: Option<String>,
    jobs_open: bool,
    shortcuts: shortcuts::Shortcuts,
    shortcuts_open: bool,
    marker_draft: Option<(u64, String)>,
    caption_draft: Option<(u64, opencuts_core::Caption)>,
}

impl Editor {
    fn shortcut_pressed(&self, ctx: &egui::Context, action: shortcuts::Action) -> bool {
        !ctx.wants_keyboard_input() && ctx.input(|input| self.shortcuts.matches(action, input))
    }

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
            Event::Ready(encoders, recent) => {
                self.home.recent = recent;
                self.output.encoders = encoders;
                self.status = "Codec tools ready".into();
            }
            Event::Info(s) => self.status = s,
            Event::GoHome(new_project) => self.return_home(new_project),
            Event::CloseAfterDiscard => {
                self.dirty = false;
                self.close_after_discard = true;
            }
            Event::Saved(path, data) => {
                self.status = format!("저장 완료  {}", path.display());
                self.home.current = Some((path, data));
                self.dirty = false;
                self.autosave.reset();
            }
            Event::Open(opened) => {
                let OpenedProject {
                    project,
                    path,
                    bytes,
                    recent,
                    recovery,
                    recovery_warning,
                } = *opened;
                self.autosave.reset();
                self.recovery_offer = recovery;
                self.home.active = true;
                self.home.creating = false;
                self.home.current = Some((path.clone(), bytes));
                self.home.recent = recent;
                self.title = path.file_stem().map(|v| v.to_string_lossy().into_owned());
                self.tab = 0;
                self.focus_mode = false;
                self.lane = Default::default();
                self.marker_draft = None;
                self.caption_draft = None;
                self.media = bin::Bin::default();
                self.project = project;
                self.monitor.reset(0);
                self.monitor.audio = if self.project.clips.iter().any(|c| !c.audio.is_empty()) {
                    monitor::MonitorAudio::Stream(0)
                } else {
                    monitor::MonitorAudio::Mute
                };
                self.undo.clear();
                self.redo.clear();
                self.selected = 0;
                self.selection = (!self.project.clips.is_empty())
                    .then_some(0)
                    .into_iter()
                    .collect();
                self.dirty = false;
                self.tab = 0;
                if let Some(warning) = recovery_warning {
                    self.status = warning;
                }
            }
            Event::Edited(p) => {
                if p.clips.len() > self.project.clips.len()
                    && p.clips.starts_with(&self.project.clips)
                {
                    self.selected = p.clips.len() - 1;
                    self.selection = vec![self.selected];
                    self.monitor.reset(self.project.duration());
                    if !self.project.clips.iter().any(|c| !c.audio.is_empty())
                        && p.clips.iter().any(|c| !c.audio.is_empty())
                    {
                        self.monitor.audio = monitor::MonitorAudio::Stream(0);
                    }
                }
                self.monitor
                    .reset(self.monitor.position.min(p.duration().saturating_sub(1)));
                self.undo.push(std::mem::replace(&mut self.project, p));
                if self.undo.len() > 50 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.dirty = true;
                self.autosave.changed();
                self.selected = self
                    .selected
                    .min(self.project.clips.len().saturating_sub(1));
                self.selection
                    .retain(|index| *index < self.project.clips.len());
                if !self.selection.contains(&self.selected)
                    && self.selected < self.project.clips.len()
                {
                    self.selection = vec![self.selected];
                }
            }
        }
    }
    /// A single slider gesture creates one undo snapshot even over many paints.
    fn adjust(&mut self, ctx: &egui::Context, index: usize, value: opencuts_core::Adjust) {
        let held = ctx.input(|i| i.pointer.primary_down());
        let coalesce = self.inspector_drag == Some(index);
        let selected_drag = held.then_some(index);
        match self.project.apply(Command::Adjust { index, value }) {
            Ok(next) if coalesce => {
                self.project = next;
                self.monitor.reset(self.monitor.position);
                self.dirty = true;
                self.redo.clear();
                self.autosave.changed();
            }
            Ok(next) => {
                self.accept(Event::Edited(next));
                self.inspector_drag = selected_drag;
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn edit(&mut self, cmd: Command) {
        let id = cmd.spec().id;
        match self.project.apply(cmd) {
            Ok(p) => self.accept(Event::Edited(p)),
            Err(e) => self.status = format!("{id}: {e}"),
        }
    }
    fn launch_project(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.task(ctx, move || home::opened(path));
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
        if self.close_after_discard {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.selected = self
            .selected
            .min(self.project.clips.len().saturating_sub(1));
        self.selection
            .retain(|index| *index < self.project.clips.len());
        if self.pending.is_none()
            && let Some(path) = self.startup.take()
        {
            self.launch_project(ctx, path);
        }
        #[cfg(feature = "ui-check")]
        self.visual_check(ctx);
        if !self.home.active {
            self.home_screen(ctx);
            return;
        }
        self.media.sync(&self.project);
        self.renders.update(ctx);
        if self.renders.busy() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status =
                "렌더가 끝나면 닫을 수 있습니다. 대기 중인 작업은 대기열에서 취소할 수 있습니다."
                    .into();
        } else if self.pending.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "진행 중인 작업이 끝나면 닫을 수 있습니다.".into();
        } else if self.dirty && ctx.input(|i| i.viewport().close_requested()) {
            let discard = rfd::MessageDialog::new()
                .set_title("저장하지 않은 변경을 버리고 닫을까요?")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if discard && let Some((path, _)) = &self.home.current {
                let path = path.clone();
                let autosave = std::mem::take(&mut self.autosave);
                self.task(ctx, move || {
                    autosave.wait_and_dismiss(&path)?;
                    Ok(Event::CloseAfterDiscard)
                });
            } else if discard {
                self.close_after_discard = true;
            }
        }
        if self.output.open {
            self.output.still = self.monitor.snapshot();
        } else {
            self.output.still = None;
        }

        if self.pending.is_none()
            && let Some((settings, path)) = self.output.show(ctx, &self.project)
        {
            self.renders.enqueue(self.project.clone(), settings, path);
            ctx.request_repaint();
        }
        self.workspace(ctx);
        self.show_recovery_offer(ctx);
        if let Some(status) =
            self.autosave
                .update(ctx, self.home.current.as_ref(), &self.project, self.dirty)
        {
            self.status = status;
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.inspector_drag = None;
        }
        if self.output.open {
            ctx.layer_painter(egui::LayerId::background()).rect_filled(
                ctx.screen_rect(),
                0.,
                egui::Color32::from_black_alpha(115),
            );
        }
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "OpenCuts",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1440., 900.])
                .with_min_inner_size([980., 680.]),
            ..Default::default()
        },
        Box::new(|cc| {
            skin::apply(&cc.egui_ctx);
            let mut editor = Editor {
                ..Default::default()
            };
            editor.shortcuts = shortcuts::Shortcuts::load();
            let startup = std::env::args_os()
                .nth(1)
                .map(std::path::PathBuf::from)
                .filter(|p| p.extension().is_some_and(|v| v == "ocproject"));
            editor.startup = startup;
            editor.task(&cc.egui_ctx, || {
                Ok(Event::Ready(Tools::discover()?.encoders()?, home::recent()))
            });
            Ok(Box::new(editor))
        }),
    )
}
#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn adding_first_audio_stream_selects_a1_after_video_only_clips() {
        let mut editor = Editor::default();
        let clip = |audio| opencuts_core::Clip {
            timeline_start: None,
            track: 0,
            kind: opencuts_core::MediaKind::Video,
            path: std::env::current_exe().expect("test executable"),
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio,
            audio_edits: vec![],
            adjust: Default::default(),
        };
        editor.project.clips.push(clip(vec![]));
        assert_eq!(editor.monitor.audio, monitor::MonitorAudio::Mute);
        let next = editor
            .project
            .apply(Command::Append(clip(vec!["Mic".into()])))
            .expect("append first audio clip");
        editor.accept(Event::Edited(next));
        assert_eq!(editor.monitor.audio, monitor::MonitorAudio::Stream(0));
    }

    #[test]
    fn slider_drag_creates_one_history_step() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        editor.project.clips.push(opencuts_core::Clip {
            timeline_start: None,
            track: 0,
            kind: opencuts_core::MediaKind::Video,
            path: std::env::current_exe().unwrap(),
            start: 0,
            end: 4_000_000_000,
            duration: 4_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Default::default(),
        });
        let held = egui::Event::PointerButton {
            pos: egui::Pos2::ZERO,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = ctx.run(
            egui::RawInput {
                events: vec![held],
                ..Default::default()
            },
            |ctx| {
                for scale in 101..=151 {
                    editor.adjust(
                        ctx,
                        0,
                        opencuts_core::Adjust {
                            scale,
                            ..Default::default()
                        },
                    );
                }
            },
        );
        assert_eq!(editor.project.clips[0].adjust.scale, 151);
        assert_eq!(editor.undo.len(), 1);
        assert_eq!(editor.undo[0].clips[0].adjust.scale, 100);
    }
}
