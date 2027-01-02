//! Debounced background snapshots of unsaved project edits.
use crate::{Editor, Event};
use anyhow::Result;
use eframe::egui;
use opencuts_core::Project;
use opencuts_project::{dismiss_recovery, write_recovery};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

const DELAY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct Autosave {
    due: Option<Instant>,
    pending: Option<(u64, Receiver<Result<()>>)>,
    generation: u64,
}

impl Autosave {
    pub(crate) fn changed(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.due = Some(Instant::now() + DELAY);
    }

    #[cfg(feature = "ui-check")]
    pub(crate) fn make_due_for_process_check(&mut self) {
        self.due = Some(Instant::now());
    }

    pub(crate) fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.due = None;
    }

    /// Poll the worker and start one snapshot after edits have been idle for 30 seconds.
    /// All file operations run off the UI thread.
    pub(crate) fn update(
        &mut self,
        ctx: &egui::Context,
        current: Option<&(PathBuf, Vec<u8>)>,
        project: &Project,
        dirty: bool,
    ) -> Option<String> {
        let finished =
            self.pending
                .as_ref()
                .and_then(|(generation, receiver)| match receiver.try_recv() {
                    Ok(result) => Some((*generation, result)),
                    Err(TryRecvError::Disconnected) => Some((
                        *generation,
                        Err(anyhow::anyhow!("자동 저장 작업이 중단됐습니다.")),
                    )),
                    Err(TryRecvError::Empty) => None,
                });
        let mut status = None;
        if let Some((generation, result)) = finished {
            self.pending = None;
            if generation == self.generation && dirty {
                status = Some(match result {
                    Ok(()) => "편집 내용 자동 복구 저장 완료".into(),
                    Err(error) => {
                        self.due = Some(Instant::now() + DELAY);
                        format!("자동 복구 저장 실패: {error:#}")
                    }
                });
            }
        }
        if dirty
            && self.pending.is_none()
            && let Some(due) = self.due
        {
            let now = Instant::now();
            if now < due {
                ctx.request_repaint_after(due - now);
            } else if let Some((path, original)) = current {
                let path = path.clone();
                let original = original.clone();
                let edited = project.clone();
                let generation = self.generation;
                let (sender, receiver) = mpsc::channel();
                let ctx = ctx.clone();
                self.pending = Some((generation, receiver));
                self.due = None;
                std::thread::spawn(move || {
                    let _ = sender.send(write_recovery(&edited, &path, &original));
                    ctx.request_repaint();
                });
            }
        }
        status
    }

    /// Wait for any in-flight snapshot, then keep but dismiss its recovery offer.
    pub(crate) fn wait_and_dismiss(self, path: &Path) -> Result<()> {
        if let Some((_, receiver)) = self.pending {
            let _ = receiver.recv();
        }
        dismiss_recovery(path)
    }
}

impl Editor {
    pub(crate) fn show_recovery_offer(&mut self, ctx: &egui::Context) {
        if self.recovery_offer.is_none() {
            return;
        }
        let choice = egui::Modal::new(egui::Id::new("project-recovery")).show(ctx, |ui| {
            ui.set_min_width(380.);
            ui.heading("저장되지 않은 편집 내용 발견");
            ui.label("이전 작업의 자동 복구 파일이 있습니다. 원본 프로젝트는 그대로 보존됩니다.");
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if ui.button("편집 내용 복구").clicked() {
                    Some(true)
                } else if ui.button("원본 프로젝트 사용").clicked() {
                    Some(false)
                } else {
                    None
                }
            })
            .inner
        });
        match choice.inner {
            Some(true) => self.restore_recovery(),
            Some(false) => {
                self.recovery_offer = None;
                if let Some((path, _)) = &self.home.current {
                    let path = path.clone();
                    self.task(ctx, move || {
                        dismiss_recovery(&path)?;
                        Ok(Event::Info(
                            "원본 프로젝트를 열었습니다. 복구 파일은 보존했습니다.".into(),
                        ))
                    });
                }
            }
            None => {}
        }
    }

    fn restore_recovery(&mut self) {
        if let Some(recovered) = self.recovery_offer.take() {
            self.undo.push(self.project.clone());
            self.project = recovered;
            self.selected = 0;
            self.selection = (!self.project.clips.is_empty())
                .then_some(0)
                .into_iter()
                .collect();
            self.monitor.reset(0);
            self.dirty = true;
            self.autosave.changed();
            self.status = "편집 내용을 복구했습니다. 프로젝트를 저장해 확정하세요.".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opencuts_project::{read_recovery, save, snapshot};
    use std::fs;

    #[test]
    fn idle_edit_is_written_by_a_worker() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        let mut edited = stored.clone();
        edited.tracks[0].locked = true;
        let mut autosave = Autosave::default();
        autosave.changed();
        autosave.due = Some(Instant::now());
        autosave.update(
            &egui::Context::default(),
            Some(&(path.clone(), original)),
            &edited,
            true,
        );
        let (_, receiver) = autosave.pending.take().expect("snapshot worker");
        receiver.recv_timeout(Duration::from_secs(5))??;
        assert_eq!(read_recovery(&path, &stored)?, Some(edited));
        Ok(())
    }

    #[test]
    fn discard_waits_for_an_in_flight_snapshot_before_dismissing_it() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        let mut edited = stored.clone();
        edited.tracks[0].locked = true;
        let mut autosave = Autosave::default();
        autosave.changed();
        autosave.due = Some(Instant::now());
        autosave.update(
            &egui::Context::default(),
            Some(&(path.clone(), original.clone())),
            &edited,
            true,
        );
        autosave.wait_and_dismiss(&path)?;
        assert_eq!(read_recovery(&path, &stored)?, None);
        assert_eq!(fs::read(path)?, original);
        Ok(())
    }

    #[test]
    fn restore_offer_keeps_the_source_file_unchanged_until_save() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        let mut edited = stored.clone();
        edited.tracks[0].locked = true;
        write_recovery(&edited, &path, &original)?;
        let offer = read_recovery(&path, &stored)?;
        let mut editor = Editor {
            project: stored,
            recovery_offer: offer,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        {
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1000., 600.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| editor.show_recovery_offer(ctx),
                )
            };
            let _ = frame(vec![]);
            let output = frame(vec![]);
            let button = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(label) if label.galley.text().contains("편집 내용 복구") => {
                        Some(label.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("restore button");
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(button),
                    egui::Event::PointerButton {
                        pos: button,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        assert_eq!(editor.project, edited);
        assert!(editor.dirty);
        assert_eq!(fs::read(path)?, original);
        Ok(())
    }

    #[test]
    fn original_project_button_dismisses_the_offer_without_deleting_it() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        let mut edited = stored.clone();
        edited.tracks[0].locked = true;
        write_recovery(&edited, &path, &original)?;
        let offer = read_recovery(&path, &stored)?;
        let mut editor = Editor {
            project: stored.clone(),
            recovery_offer: offer,
            ..Default::default()
        };
        editor
            .home
            .current
            .replace((path.clone(), original.clone()));
        let ctx = egui::Context::default();
        {
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1000., 600.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| editor.show_recovery_offer(ctx),
                )
            };
            let _ = frame(vec![]);
            let output = frame(vec![]);
            let button = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(label)
                        if label.galley.text().contains("원본 프로젝트 사용") =>
                    {
                        Some(label.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("original project button");
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(button),
                    egui::Event::PointerButton {
                        pos: button,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        let answer = editor
            .pending
            .take()
            .expect("dismiss task")
            .recv_timeout(Duration::from_secs(5))??;
        editor.accept(answer);
        assert!(editor.recovery_offer.is_none());
        assert!(!editor.dirty);
        assert_eq!(editor.project, stored);
        assert_eq!(read_recovery(&path, &stored)?, None);
        assert!(opencuts_project::recovery_path(&path).exists());
        assert_eq!(fs::read(path)?, original);
        Ok(())
    }
}
