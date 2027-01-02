//! Opt-in framebuffer regression capture. Only the app viewport is captured.
use crate::Editor;
use eframe::egui;
use opencuts_core::{Command, MediaKind, TrackState};
use std::{io::Write, path::PathBuf, time::Duration};

#[derive(Default)]
pub struct Capture {
    frames: u8,
    waiting_frames: u16,
    requested: bool,
    autosave_triggered: bool,
}
impl Editor {
    pub fn visual_check(&mut self, ctx: &egui::Context) {
        // Exercise the real edit and autosave paths in a disposable project process.
        // The normal application build has no access to this opt-in check.
        if std::env::var_os("OPENCUTS_TEST_AUTOSAVE").is_some()
            && !self.capture.autosave_triggered
            && self.home.active
            && self.recovery_offer.is_none()
            && !self.project.clips.is_empty()
        {
            self.capture.autosave_triggered = true;
            let state = self.project.tracks[0];
            self.edit(Command::SetTrackState {
                track: 0,
                state: TrackState {
                    locked: !state.locked,
                    ..state
                },
            });
            if self.dirty {
                self.autosave.make_due_for_process_check();
            }
        }
        let Some(path) = std::env::var_os("OPENCUTS_TEST_FRAME").map(PathBuf::from) else {
            return;
        };
        if let Some(image) = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        }) {
            let mut out = format!("P6\n{} {}\n255\n", image.width(), image.height()).into_bytes();
            for px in &image.pixels {
                out.extend_from_slice(&px.to_array()[..3]);
            }
            let saved = std::fs::File::create_new(path).and_then(|mut f| f.write_all(&out));
            if let Err(e) = saved {
                eprintln!("Frame capture: {e}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.pending.is_some() || self.startup.is_some() {
            return;
        }
        let view = std::env::var("OPENCUTS_TEST_VIEW").unwrap_or_default();
        if view == "create" {
            self.visual_create_form();
        }
        if self.capture.frames == 0 {
            match view.as_str() {
                "export" => self.output.open = true,
                "audio" => self.tab = 1,
                "audiobus" => {
                    self.tab = 1;
                    self.monitor.audio = crate::monitor::MonitorAudio::Stream(1);
                    if self.monitor.position != 1_000_000_000 {
                        self.monitor.reset(1_000_000_000);
                    }
                }
                "audiomix" => {
                    self.tab = 1;
                    self.monitor.audio = crate::monitor::MonitorAudio::Mix;
                    if self.monitor.position != 1_000_000_000 {
                        self.monitor.reset(1_000_000_000);
                    }
                }
                "shortcuts" => self.shortcuts_open = true,
                "multiselect" => {
                    self.selection = (0..self.project.clips.len()).collect();
                    if let Some(last) = self.selection.last() {
                        self.selected = *last;
                    }
                }
                "keyboardnext" if self.project.clips.len() > 1 => {
                    self.selected = 0;
                    self.selection = vec![0];
                    self.lane.select_neighbor(
                        &self.project,
                        &mut self.selected,
                        &mut self.selection,
                        self.monitor.position,
                        true,
                    );
                }
                "keyboardrange" if self.project.clips.len() > 1 => {
                    self.selected = 0;
                    self.selection = vec![0];
                    self.lane.extend_to_neighbor(
                        &self.project,
                        &mut self.selected,
                        &mut self.selection,
                        self.monitor.position,
                        true,
                    );
                }
                "middleclip" if self.project.clips.len() > 1 => {
                    self.selected = self.project.clips.len() / 2;
                    self.selection = vec![self.selected];
                }
                "marker" if !self.project.markers.is_empty() => {
                    self.lane.selected_marker = self
                        .project
                        .markers
                        .get(self.project.markers.len() / 2)
                        .map(|marker| marker.at);
                    self.selection.clear();
                    if let Some(at) = self.lane.selected_marker {
                        let target = at.min(self.project.duration().saturating_sub(1));
                        if self.monitor.position != target {
                            self.monitor.reset(target);
                        }
                    }
                }
                "caption" if !self.project.captions.is_empty() => {
                    self.lane.selected_caption = self.project.captions.first().map(|item| item.at);
                    self.selection.clear();
                    if let Some(caption) = self.project.captions.first() {
                        let target = caption.at.saturating_add(300_000_000).min(caption.end - 1);
                        if self.monitor.position != target {
                            self.monitor.reset(target);
                        }
                    }
                }
                "splitall" => {
                    self.selected = 0;
                    self.selection = vec![0];
                    if self.monitor.position != 1_500_000_000 {
                        self.monitor.reset(1_500_000_000);
                    }
                }
                "trackcontrols" => {
                    self.selected = 1;
                    self.selection = vec![1];
                    if self.monitor.position != 1_500_000_000 {
                        self.monitor.reset(1_500_000_000);
                    }
                }
                "rolling" => {
                    self.selected = 0;
                    self.selection = vec![0];
                    self.lane.show_rolling_for_visual_check();
                    if self.monitor.position != 2_250_000_000 {
                        self.monitor.reset(2_250_000_000);
                    }
                }
                "slip" => {
                    self.selected = 0;
                    self.selection = vec![0];
                    self.tab = 2;
                    self.lane.show_slipping_for_visual_check();
                    if self.monitor.position != 500_000_000 {
                        self.monitor.reset(500_000_000);
                    }
                }
                "slide" => {
                    self.selected = 1;
                    self.selection = vec![1];
                    self.lane.show_sliding_for_visual_check();
                    if self.monitor.position != 1_250_000_000 {
                        self.monitor.reset(1_250_000_000);
                    }
                }
                _ => {}
            }
        }
        let media_ready = self.project.clips.iter().all(|clip| {
            self.media.art.get(&clip.path).is_some_and(|art| {
                let frames = if clip.kind == MediaKind::Audio { 0 } else { 8 };
                !art.error.is_empty()
                    || (art.film.len() == frames && art.peaks.len() >= clip.audio.len())
            })
        });
        if !self.home.active
            || self.project.clips.is_empty()
            || self.monitor.snapshot().is_some() && media_ready
        {
            self.capture.frames = self.capture.frames.saturating_add(1);
        } else {
            self.capture.waiting_frames = self.capture.waiting_frames.saturating_add(1);
            if self.capture.waiting_frames >= 200 {
                eprintln!("Visual capture timed out waiting for preview or media");
                self.capture.frames = 6;
            }
        }
        if self.capture.frames >= 6 && !self.capture.requested {
            self.capture.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        ctx.request_repaint_after(Duration::from_millis(40));
    }
}
